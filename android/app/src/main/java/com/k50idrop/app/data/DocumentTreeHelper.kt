package com.k50idrop.app.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.core.content.IntentCompat
import androidx.documentfile.provider.DocumentFile
import com.k50idrop.app.network.UploadSource
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

object DocumentTreeHelper {

    private const val MAX_FOLDER_DEPTH = 16
    private const val MAX_FOLDER_FILES = 1000

    suspend fun resolveDocumentUris(
        context: Context,
        uris: List<Uri>,
    ): List<UploadSource> = withContext(Dispatchers.IO) {
        uris.distinct().mapNotNull { uri ->
            resolveSingleUri(context, uri)
        }
    }

    suspend fun resolveTreeUri(
        context: Context,
        treeUri: Uri,
    ): List<UploadSource> = withContext(Dispatchers.IO) {
        val rootDoc = DocumentFile.fromTreeUri(context, treeUri) ?: return@withContext emptyList()
        val rootName = sanitizeSegment(rootDoc.name ?: "Folder")
        val collected = mutableListOf<UploadSource>()
        val visited = mutableSetOf<String>()

        fun traverse(dir: DocumentFile, prefix: String, depth: Int) {
            if (depth > MAX_FOLDER_DEPTH || collected.size >= MAX_FOLDER_FILES) return
            val dirKey = dir.uri.toString()
            if (!visited.add(dirKey)) return

            val children = try {
                dir.listFiles()
            } catch (_: Exception) {
                emptyArray()
            }

            for (child in children) {
                if (collected.size >= MAX_FOLDER_FILES) break
                val childName = sanitizeSegment(child.name ?: "item")
                val relPath = "$prefix/$childName"
                if (child.isDirectory) {
                    traverse(child, relPath, depth + 1)
                } else if (child.isFile) {
                    val mime = child.type
                        ?: context.contentResolver.getType(child.uri)
                        ?: "application/octet-stream"
                    val size = child.length().takeIf { it > 0L } ?: queryFileSize(context, child.uri)
                    collected.add(
                        UploadSource(
                            uri = child.uri,
                            relativeName = relPath,
                            mimeType = mime,
                            sizeBytes = size,
                        )
                    )
                }
            }
        }

        if (rootDoc.isDirectory) {
            traverse(rootDoc, rootName, 0)
        } else if (rootDoc.isFile) {
            resolveSingleUri(context, rootDoc.uri)?.let(collected::add)
        }

        collected
    }

    fun extractSharedUris(intent: Intent): List<Uri> {
        val uris = LinkedHashSet<Uri>()
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val single = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                if (single != null) uris.add(single)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val many = IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                if (many != null) uris.addAll(many)
            }
        }

        // Some Android apps populate ClipData instead of or alongside EXTRA_STREAM
        val clip = intent.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i).uri?.let(uris::add)
            }
        }

        return uris.toList()
    }

    private fun resolveSingleUri(context: Context, uri: Uri): UploadSource? {
        val resolver = context.contentResolver
        var displayName: String? = null
        var sizeBytes = -1L

        try {
            resolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (nameIdx >= 0) displayName = cursor.getString(nameIdx)
                    val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) sizeBytes = cursor.getLong(sizeIdx)
                }
            }
        } catch (_: Exception) {
        }

        val safeName = sanitizeSegment(
            displayName?.takeIf { it.isNotBlank() }
                ?: uri.lastPathSegment?.substringAfterLast('/')
                ?: "shared_file"
        )
        val mime = resolver.getType(uri) ?: "application/octet-stream"

        return UploadSource(
            uri = uri,
            relativeName = safeName,
            mimeType = mime,
            sizeBytes = sizeBytes,
        )
    }

    private fun queryFileSize(context: Context, uri: Uri): Long {
        return try {
            context.contentResolver.query(
                uri,
                arrayOf(OpenableColumns.SIZE),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (idx >= 0 && !cursor.isNull(idx)) cursor.getLong(idx) else -1L
                } else -1L
            } ?: -1L
        } catch (_: Exception) {
            -1L
        }
    }

    private fun sanitizeSegment(name: String): String {
        val clean = name.replace('\\', '/').substringAfterLast('/').trim()
        return if (clean.isEmpty() || clean == "." || clean == "..") "file" else clean
    }
}
