package com.k50idrop.app.network

import android.content.ContentValues
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import com.google.gson.JsonObject
import com.k50idrop.app.model.AuthStatusResponse
import com.k50idrop.app.model.FeedItem
import com.k50idrop.app.model.ItemsResponse
import com.k50idrop.app.model.PairResponse
import com.k50idrop.app.model.ProbeOutcome
import com.k50idrop.app.model.UploadProgress
import com.k50idrop.app.model.WsEvent
import com.k50idrop.app.util.UrlUtils
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.MultipartBody
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.BufferedSink
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.UUID
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

class ApiException(
    val statusCode: Int,
    override val message: String,
) : IOException(message)

data class UploadSource(
    val uri: Uri,
    val relativeName: String,
    val mimeType: String,
    val sizeBytes: Long,
)

data class DownloadResult(
    val savedUri: Uri?,
    val displayPath: String,
    val fileName: String,
)

interface WsCallbacks {
    fun onConnected()
    fun onEvent(event: WsEvent)
    fun onDisconnected(reason: String)
}

class K50iApiClient {

    private val jsonMediaType = "application/json; charset=utf-8".toMediaType()

    val sharedHttpClient: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(6, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(0, TimeUnit.SECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    private val probeClient: OkHttpClient = sharedHttpClient.newBuilder()
        .connectTimeout(2500, TimeUnit.MILLISECONDS)
        .readTimeout(2500, TimeUnit.MILLISECONDS)
        .writeTimeout(2500, TimeUnit.MILLISECONDS)
        .callTimeout(3000, TimeUnit.MILLISECONDS)
        .build()

    private val transferClient: OkHttpClient = sharedHttpClient.newBuilder()
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(120, TimeUnit.SECONDS)
        .writeTimeout(0, TimeUnit.SECONDS)
        .callTimeout(0, TimeUnit.SECONDS)
        .build()

    suspend fun probeHealthAndAuth(baseUrl: String, token: String?): ProbeOutcome =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) {
                return@withContext ProbeOutcome(reachable = false, error = "Invalid URL")
            }

            val startNs = System.nanoTime()
            try {
                val healthReq = Request.Builder()
                    .url("$normalized/api/health")
                    .get()
                    .build()

                val healthResp = probeClient.newCall(healthReq).execute().use { resp ->
                    val body = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) {
                        return@withContext ProbeOutcome(
                            reachable = false,
                            error = "HTTP ${resp.code}",
                        )
                    }
                    ProtocolParser.parseHealthResponse(body)
                }

                val latencyMs = ((System.nanoTime() - startNs) / 1_000_000L).coerceAtLeast(1L)
                if (healthResp == null || !healthResp.ok || (healthResp.app.isNotBlank() && healthResp.app != "k50i-drop")) {
                    return@withContext ProbeOutcome(
                        reachable = false,
                        error = "Not a K50i Drop server",
                    )
                }

                var isAuthenticated = false
                if (!token.isNullOrBlank()) {
                    try {
                        val authReq = Request.Builder()
                            .url("$normalized/api/auth/status")
                            .addHeader("x-device-token", token)
                            .get()
                            .build()
                        probeClient.newCall(authReq).execute().use { authResp ->
                            if (authResp.isSuccessful) {
                                val parsed = ProtocolParser.parseAuthStatusResponse(authResp.body?.string().orEmpty())
                                isAuthenticated = parsed.authenticated
                            }
                        }
                    } catch (_: Exception) {
                        // Health passed; auth check is best-effort
                    }
                }

                ProbeOutcome(
                    reachable = true,
                    latencyMs = latencyMs,
                    authenticated = isAuthenticated,
                    appVersion = healthResp.version,
                )
            } catch (e: Exception) {
                ProbeOutcome(
                    reachable = false,
                    error = e.message ?: "Unreachable",
                )
            }
        }

    suspend fun checkAuthStatus(baseUrl: String, token: String?): AuthStatusResponse =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

            val builder = Request.Builder()
                .url("$normalized/api/auth/status")
                .get()
            if (!token.isNullOrBlank()) {
                builder.addHeader("x-device-token", token)
            }

            probeClient.newCall(builder.build()).execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
                }
                ProtocolParser.parseAuthStatusResponse(body)
            }
        }

    suspend fun pairWithPin(baseUrl: String, pin: String, deviceName: String): PairResponse =
        pairInternal(baseUrl = baseUrl, pin = pin, pairToken = null, deviceName = deviceName)

    suspend fun pairWithToken(baseUrl: String, pairToken: String, deviceName: String): PairResponse =
        pairInternal(baseUrl = baseUrl, pin = null, pairToken = pairToken, deviceName = deviceName)

    private suspend fun pairInternal(
        baseUrl: String,
        pin: String?,
        pairToken: String?,
        deviceName: String,
    ): PairResponse = withContext(Dispatchers.IO) {
        val normalized = UrlUtils.normalizeUrl(baseUrl)
        if (normalized.isEmpty()) throw ApiException(0, "Enter a valid PC URL")

        val payload = JsonObject().apply {
            if (!pin.isNullOrBlank()) addProperty("pin", pin.trim())
            if (!pairToken.isNullOrBlank()) addProperty("pairToken", pairToken.trim())
            addProperty("deviceName", deviceName.trim().ifEmpty { "Redmi K50i" })
        }

        val req = Request.Builder()
            .url("$normalized/api/pair")
            .post(payload.toString().toRequestBody(jsonMediaType))
            .build()

        sharedHttpClient.newCall(req).execute().use { resp ->
            val body = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) {
                throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
            }
            val parsed = ProtocolParser.parsePairResponse(body)
            if (parsed.token.isNullOrBlank()) {
                throw ApiException(resp.code, parsed.error ?: "Server did not return a pairing token")
            }
            parsed
        }
    }

    suspend fun fetchItems(baseUrl: String, token: String): ItemsResponse =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

            val req = Request.Builder()
                .url("$normalized/api/items")
                .addHeader("x-device-token", token)
                .get()
                .build()

            sharedHttpClient.newCall(req).execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
                }
                ProtocolParser.parseItemsResponse(body)
            }
        }

    suspend fun sendText(baseUrl: String, token: String, text: String): FeedItem =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

            val payload = JsonObject().apply {
                addProperty("text", text)
            }

            val req = Request.Builder()
                .url("$normalized/api/text")
                .addHeader("x-device-token", token)
                .post(payload.toString().toRequestBody(jsonMediaType))
                .build()

            sharedHttpClient.newCall(req).execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
                }
                ProtocolParser.parseTextCreatedResponse(body)
                    ?: throw ApiException(resp.code, "Unexpected response from server")
            }
        }

    suspend fun sendToPcClipboard(baseUrl: String, token: String, text: String) =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

            val payload = JsonObject().apply {
                addProperty("text", text)
            }

            val req = Request.Builder()
                .url("$normalized/api/pc-clipboard")
                .addHeader("x-device-token", token)
                .post(payload.toString().toRequestBody(jsonMediaType))
                .build()

            sharedHttpClient.newCall(req).execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
                }
            }
        }

    suspend fun deleteItem(baseUrl: String, token: String, id: String) =
        withContext(Dispatchers.IO) {
            val normalized = UrlUtils.normalizeUrl(baseUrl)
            if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

            val req = Request.Builder()
                .url("$normalized/api/items/${Uri.encode(id)}")
                .addHeader("x-device-token", token)
                .delete()
                .build()

            sharedHttpClient.newCall(req).execute().use { resp ->
                val body = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw ApiException(resp.code, ProtocolParser.parseErrorMessage(body, resp.code))
                }
            }
        }

    suspend fun uploadFiles(
        context: Context,
        baseUrl: String,
        token: String,
        sources: List<UploadSource>,
        onProgress: (UploadProgress) -> Unit,
    ): List<FeedItem> = withContext(Dispatchers.IO) {
        if (sources.isEmpty()) return@withContext emptyList()
        val normalized = UrlUtils.normalizeUrl(baseUrl)
        if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

        val uploadId = UUID.randomUUID().toString().replace("-", "").take(12)
        val totalKnownBytes = sources.sumOf { if (it.sizeBytes > 0L) it.sizeBytes else 0L }
        val sentBytes = AtomicLong(0L)
        val lastEmitMs = AtomicLong(0L)

        val multipartBuilder = MultipartBody.Builder().setType(MultipartBody.FORM)
        for (source in sources) {
            val mediaType = source.mimeType.toMediaTypeOrNull()
                ?: "application/octet-stream".toMediaType()
            val body = StreamingUriRequestBody(
                context = context,
                source = source,
                mediaType = mediaType,
                onBytesWritten = { delta ->
                    val current = sentBytes.addAndGet(delta)
                    val now = System.currentTimeMillis()
                    val prev = lastEmitMs.get()
                    if (now - prev >= 80L || (totalKnownBytes in 1..current)) {
                        if (lastEmitMs.compareAndSet(prev, now) || (totalKnownBytes in 1..current)) {
                            onProgress(
                                UploadProgress(
                                    uploadId = uploadId,
                                    fileName = source.relativeName,
                                    receivedBytes = current,
                                    totalBytes = totalKnownBytes.coerceAtLeast(current),
                                    sender = "This device",
                                    isLocal = true,
                                )
                            )
                        }
                    }
                },
            )
            multipartBuilder.addFormDataPart("files", source.relativeName, body)
        }

        val request = Request.Builder()
            .url("$normalized/api/upload")
            .addHeader("x-device-token", token)
            .addHeader("x-upload-id", uploadId)
            .post(multipartBuilder.build())
            .build()

        transferClient.newCall(request).execute().use { resp ->
            val respBody = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) {
                throw ApiException(resp.code, ProtocolParser.parseErrorMessage(respBody, resp.code))
            }
            ProtocolParser.parseUploadResponse(respBody)
        }
    }

    suspend fun downloadToDownloads(
        context: Context,
        baseUrl: String,
        token: String,
        item: FeedItem,
        onProgress: (Long, Long) -> Unit = { _, _ -> },
    ): DownloadResult = withContext(Dispatchers.IO) {
        val normalized = UrlUtils.normalizeUrl(baseUrl)
        if (normalized.isEmpty()) throw ApiException(0, "Invalid server URL")

        val req = Request.Builder()
            .url("$normalized/api/files/${Uri.encode(item.id)}?download=1")
            .addHeader("x-device-token", token)
            .get()
            .build()

        transferClient.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                val errBody = resp.body?.string()
                throw ApiException(resp.code, ProtocolParser.parseErrorMessage(errBody, resp.code))
            }

            val body = resp.body ?: throw ApiException(resp.code, "Empty response body")
            val totalBytes = body.contentLength().takeIf { it > 0L } ?: item.size
            val fileName = sanitizeDisplayFileName(item.downloadFileName)
            val mimeType = item.mimeType?.takeIf { it.isNotBlank() }
                ?: resp.header("Content-Type")?.substringBefore(';')?.trim()
                ?: "application/octet-stream"

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                saveViaMediaStore(context, body.byteStream(), fileName, mimeType, totalBytes, onProgress)
            } else {
                saveLegacyExternalDownloads(context, body.byteStream(), fileName, mimeType, totalBytes, onProgress)
            }
        }
    }

    fun connectWebSocket(
        baseUrl: String,
        token: String,
        callbacks: WsCallbacks,
    ): WebSocket? {
        val wsUrl = UrlUtils.toWebSocketUrl(baseUrl, token)
        if (wsUrl.isEmpty()) return null

        val req = Request.Builder()
            .url(wsUrl)
            .addHeader("x-device-token", token)
            .build()

        return sharedHttpClient.newWebSocket(
            req,
            object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    callbacks.onConnected()
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    ProtocolParser.parseWsMessage(text)?.let(callbacks::onEvent)
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    webSocket.close(1000, null)
                    callbacks.onDisconnected(reason.ifBlank { "Closed ($code)" })
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    callbacks.onDisconnected(reason.ifBlank { "Closed ($code)" })
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    callbacks.onDisconnected(t.message ?: "Connection lost")
                }
            },
        )
    }

    private fun saveViaMediaStore(
        context: Context,
        inputStream: java.io.InputStream,
        fileName: String,
        mimeType: String,
        totalBytes: Long,
        onProgress: (Long, Long) -> Unit,
    ): DownloadResult {
        val resolver = context.contentResolver
        val relativeDir = "${Environment.DIRECTORY_DOWNLOADS}/K50i-Drop"
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, fileName)
            put(MediaStore.MediaColumns.MIME_TYPE, mimeType)
            put(MediaStore.MediaColumns.RELATIVE_PATH, relativeDir)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }

        val itemUri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("Could not create file in Downloads/K50i-Drop")

        try {
            resolver.openOutputStream(itemUri)?.use { out ->
                copyWithProgress(inputStream, out, totalBytes, onProgress)
            } ?: throw IOException("Could not open output stream for $fileName")

            val doneValues = ContentValues().apply {
                put(MediaStore.MediaColumns.IS_PENDING, 0)
            }
            resolver.update(itemUri, doneValues, null, null)

            return DownloadResult(
                savedUri = itemUri,
                displayPath = "Downloads/K50i-Drop/$fileName",
                fileName = fileName,
            )
        } catch (e: Exception) {
            try {
                resolver.delete(itemUri, null, null)
            } catch (_: Exception) {
            }
            throw e
        }
    }

    @Suppress("DEPRECATION")
    private fun saveLegacyExternalDownloads(
        context: Context,
        inputStream: java.io.InputStream,
        fileName: String,
        mimeType: String,
        totalBytes: Long,
        onProgress: (Long, Long) -> Unit,
    ): DownloadResult {
        val downloadsDir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        val targetDir = File(downloadsDir, "K50i-Drop")
        if (!targetDir.exists() && !targetDir.mkdirs()) {
            throw IOException("Cannot create Downloads/K50i-Drop folder")
        }

        val targetFile = createUniqueFile(targetDir, fileName)
        FileOutputStream(targetFile).use { out ->
            copyWithProgress(inputStream, out, totalBytes, onProgress)
        }

        MediaScannerConnection.scanFile(
            context,
            arrayOf(targetFile.absolutePath),
            arrayOf(mimeType),
            null,
        )

        return DownloadResult(
            savedUri = Uri.fromFile(targetFile),
            displayPath = "Downloads/K50i-Drop/${targetFile.name}",
            fileName = targetFile.name,
        )
    }

    private fun createUniqueFile(dir: File, name: String): File {
        var candidate = File(dir, name)
        if (!candidate.exists()) return candidate
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        val ext = if (dot > 0) name.substring(dot) else ""
        var counter = 1
        while (candidate.exists()) {
            candidate = File(dir, "$stem ($counter)$ext")
            counter += 1
        }
        return candidate
    }

    private fun copyWithProgress(
        input: java.io.InputStream,
        output: java.io.OutputStream,
        totalBytes: Long,
        onProgress: (Long, Long) -> Unit,
    ) {
        val buffer = ByteArray(64 * 1024)
        var downloaded = 0L
        var lastReportAt = 0L
        input.use { src ->
            while (true) {
                val read = src.read(buffer)
                if (read == -1) break
                output.write(buffer, 0, read)
                downloaded += read
                val now = System.currentTimeMillis()
                if (now - lastReportAt >= 100L) {
                    lastReportAt = now
                    onProgress(downloaded, totalBytes)
                }
            }
            output.flush()
            onProgress(downloaded, totalBytes.coerceAtLeast(downloaded))
        }
    }

    private fun sanitizeDisplayFileName(raw: String): String {
        val clean = raw.substringAfterLast('/').substringAfterLast('\\').trim()
        return clean.ifBlank { "k50i-drop-file" }.replace(Regex("[<>:\"|?*\\x00-\\x1F]"), "_")
    }

    private class StreamingUriRequestBody(
        private val context: Context,
        private val source: UploadSource,
        private val mediaType: MediaType,
        private val onBytesWritten: (Long) -> Unit,
    ) : RequestBody() {

        override fun contentType(): MediaType = mediaType

        override fun contentLength(): Long = if (source.sizeBytes > 0L) source.sizeBytes else -1L

        override fun writeTo(sink: BufferedSink) {
            val stream = context.contentResolver.openInputStream(source.uri)
                ?: throw IOException("Cannot read ${source.relativeName}")
            stream.use { input ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read == -1) break
                    sink.write(buffer, 0, read)
                    onBytesWritten(read.toLong())
                }
            }
        }
    }
}
