package com.k50idrop.app

import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.Gravity
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONObject
import java.io.BufferedOutputStream
import java.io.OutputStreamWriter
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity() {

    private val prefs by lazy { getSharedPreferences("k50i_drop_prefs", MODE_PRIVATE) }
    private val executor = Executors.newSingleThreadExecutor()

    private lateinit var urlInput: EditText
    private lateinit var pinInput: EditText
    private lateinit var statusView: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#0B0F17"))
            setPadding(56, 84, 56, 56)
        }

        val title = TextView(this).apply {
            text = "K50i Drop"
            textSize = 24f
            setTextColor(Color.parseColor("#EEF2F8"))
        }

        val subtitle = TextView(this).apply {
            text = "Pair once with your PC, then use Android Share → K50i Drop anywhere."
            textSize = 14f
            setTextColor(Color.parseColor("#93A1B8"))
            setPadding(0, 8, 0, 32)
        }

        urlInput = EditText(this).apply {
            hint = "PC URL (e.g. http://10.10.0.159:3456)"
            setText(prefs.getString("server_url", "http://10.10.0.159:3456"))
            setTextColor(Color.WHITE)
            setHintTextColor(Color.parseColor("#64748B"))
        }

        pinInput = EditText(this).apply {
            hint = "6-digit Pairing PIN"
            setTextColor(Color.WHITE)
            setHintTextColor(Color.parseColor("#64748B"))
        }

        val pairBtn = Button(this).apply {
            text = "Pair with PC"
            setOnClickListener { pairWithPc() }
        }

        val openWebBtn = Button(this).apply {
            text = "Open Web App in Browser"
            setOnClickListener {
                val base = normalizeUrl(urlInput.text.toString())
                if (base.isNotEmpty()) {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(base)))
                }
            }
        }

        statusView = TextView(this).apply {
            textSize = 14f
            setTextColor(Color.parseColor("#10B981"))
            gravity = Gravity.START
            setPadding(0, 28, 0, 0)
            val savedToken = prefs.getString("device_token", null)
            text = if (savedToken != null) "Status: Paired & ready for Share Sheet" else "Status: Not paired yet"
        }

        root.addView(title)
        root.addView(subtitle)
        root.addView(urlInput)
        root.addView(pinInput)
        root.addView(pairBtn)
        root.addView(openWebBtn)
        root.addView(statusView)
        setContentView(root)

        handleShareIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    private fun normalizeUrl(raw: String): String {
        val trimmed = raw.trim().trimEnd('/')
        if (trimmed.isEmpty()) return ""
        return if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) trimmed else "http://$trimmed"
    }

    private fun pairWithPc() {
        val baseUrl = normalizeUrl(urlInput.text.toString())
        val pin = pinInput.text.toString().trim()
        if (baseUrl.isEmpty() || pin.isEmpty()) {
            statusView.text = "Enter both PC URL and 6-digit PIN."
            return
        }
        statusView.text = "Pairing…"

        executor.execute {
            try {
                val conn = (URL("$baseUrl/api/pair").openConnection() as HttpURLConnection).apply {
                    requestMethod = "POST"
                    setRequestProperty("Content-Type", "application/json")
                    doOutput = true
                    connectTimeout = 5000
                    readTimeout = 10000
                }
                val body = JSONObject().apply {
                    put("pin", pin)
                    put("deviceName", "${Build.MANUFACTURER} ${Build.MODEL}")
                }
                OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use {
                    it.write(body.toString())
                }
                val code = conn.responseCode
                val respText = (if (code in 200..299) conn.inputStream else conn.errorStream)
                    ?.bufferedReader()?.readText().orEmpty()
                if (code !in 200..299) {
                    throw RuntimeException("HTTP $code: $respText")
                }
                val json = JSONObject(respText)
                val token = json.getString("token")
                prefs.edit()
                    .putString("server_url", baseUrl)
                    .putString("device_token", token)
                    .apply()

                runOnUiThread {
                    statusView.text = "Paired! You can now share from any app → K50i Drop."
                    Toast.makeText(this, "Paired with PC!", Toast.LENGTH_SHORT).show()
                }
            } catch (e: Exception) {
                runOnUiThread {
                    statusView.text = "Pairing failed: ${e.message}"
                }
            }
        }
    }

    private fun handleShareIntent(intent: Intent?) {
        if (intent == null) return
        val action = intent.action ?: return
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return

        val baseUrl = prefs.getString("server_url", null)
        val token = prefs.getString("device_token", null)
        if (baseUrl.isNullOrEmpty() || token.isNullOrEmpty()) {
            statusView.text = "Please pair with your PC first before sharing."
            return
        }

        val uris = mutableListOf<Uri>()
        if (action == Intent.ACTION_SEND) {
            @Suppress("DEPRECATION")
            val single: Uri? = intent.getParcelableExtra(Intent.EXTRA_STREAM)
            if (single != null) uris.add(single)
        } else {
            @Suppress("DEPRECATION")
            val many: ArrayList<Uri>? = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            if (many != null) uris.addAll(many)
        }

        val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT)
        if (uris.isEmpty() && !sharedText.isNullOrBlank()) {
            sendSharedText(baseUrl, token, sharedText)
        } else if (uris.isNotEmpty()) {
            sendSharedFiles(baseUrl, token, uris)
        }
    }

    private fun sendSharedText(baseUrl: String, token: String, text: String) {
        statusView.text = "Sending text to PC…"
        executor.execute {
            try {
                val conn = (URL("$baseUrl/api/text").openConnection() as HttpURLConnection).apply {
                    requestMethod = "POST"
                    setRequestProperty("Content-Type", "application/json")
                    setRequestProperty("x-device-token", token)
                    doOutput = true
                    connectTimeout = 5000
                }
                val body = JSONObject().apply { put("text", text) }
                OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use {
                    it.write(body.toString())
                }
                if (conn.responseCode !in 200..299) {
                    throw RuntimeException("HTTP ${conn.responseCode}")
                }
                runOnUiThread {
                    Toast.makeText(this, "Sent to PC!", Toast.LENGTH_SHORT).show()
                    finish()
                }
            } catch (e: Exception) {
                runOnUiThread {
                    statusView.text = "Send failed: ${e.message}"
                }
            }
        }
    }

    private fun sendSharedFiles(baseUrl: String, token: String, uris: List<Uri>) {
        statusView.text = "Sending ${uris.size} file(s) to PC…"
        executor.execute {
            try {
                val boundary = "----K50iDrop${UUID.randomUUID()}"
                val conn = (URL("$baseUrl/api/upload").openConnection() as HttpURLConnection).apply {
                    requestMethod = "POST"
                    setChunkedStreamingMode(64 * 1024)
                    setRequestProperty("Content-Type", "multipart/form-data; boundary=$boundary")
                    setRequestProperty("x-device-token", token)
                    doOutput = true
                    connectTimeout = 8000
                }

                BufferedOutputStream(conn.outputStream).use { out ->
                    for (uri in uris) {
                        val fileName = resolveFileName(uri)
                        val mime = contentResolver.getType(uri) ?: "application/octet-stream"
                        val header = "--$boundary\r\n" +
                            "Content-Disposition: form-data; name=\"files\"; filename=\"$fileName\"\r\n" +
                            "Content-Type: $mime\r\n\r\n"
                        out.write(header.toByteArray(Charsets.UTF_8))

                        contentResolver.openInputStream(uri)?.use { input ->
                            val buf = ByteArray(64 * 1024)
                            while (true) {
                                val read = input.read(buf)
                                if (read == -1) break
                                out.write(buf, 0, read)
                            }
                        }
                        out.write("\r\n".toByteArray(Charsets.UTF_8))
                    }
                    out.write("--$boundary--\r\n".toByteArray(Charsets.UTF_8))
                    out.flush()
                }

                if (conn.responseCode !in 200..299) {
                    throw RuntimeException("HTTP ${conn.responseCode}")
                }
                runOnUiThread {
                    Toast.makeText(this, "Sent ${uris.size} file(s) to PC!", Toast.LENGTH_SHORT).show()
                    finish()
                }
            } catch (e: Exception) {
                runOnUiThread {
                    statusView.text = "Upload failed: ${e.message}"
                }
            }
        }
    }

    private fun resolveFileName(uri: Uri): String {
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) {
                    val name = cursor.getString(idx)
                    if (!name.isNullOrBlank()) return name
                }
            }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "shared_file"
    }
}
