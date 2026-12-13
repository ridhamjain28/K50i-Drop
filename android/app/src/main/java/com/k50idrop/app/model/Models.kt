package com.k50idrop.app.model

enum class FeedFilter(val label: String) {
    ALL("All"),
    FILES("Files"),
    MEDIA("Media"),
    TEXT("Text"),
}

enum class ConnectionState(val label: String) {
    UNPAIRED("Not paired"),
    DISCONNECTED("Offline"),
    PROBING("Probing networks…"),
    CONNECTING("Connecting…"),
    CONNECTED("Connected"),
}

data class FeedItem(
    val id: String,
    val kind: String,
    val sender: String = "Device",
    val createdAt: String = "",
    val text: String? = null,
    val isUrl: Boolean = false,
    val fileName: String? = null,
    val relativePath: String? = null,
    val mimeType: String? = null,
    val size: Long = 0L,
) {
    val isText: Boolean
        get() = kind.equals("text", ignoreCase = true)

    val isFile: Boolean
        get() = kind.equals("file", ignoreCase = true)

    val isImage: Boolean
        get() {
            if (!isFile) return false
            val mime = mimeType?.lowercase().orEmpty()
            if (mime.startsWith("image/")) return true
            val ext = (fileName ?: relativePath).orEmpty().substringAfterLast('.', "").lowercase()
            return ext in setOf("jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif")
        }

    val isVideo: Boolean
        get() {
            if (!isFile) return false
            val mime = mimeType?.lowercase().orEmpty()
            if (mime.startsWith("video/")) return true
            val ext = (fileName ?: relativePath).orEmpty().substringAfterLast('.', "").lowercase()
            return ext in setOf("mp4", "mkv", "mov", "webm", "avi", "3gp", "m4v")
        }

    val isAudio: Boolean
        get() {
            if (!isFile) return false
            val mime = mimeType?.lowercase().orEmpty()
            if (mime.startsWith("audio/")) return true
            val ext = (fileName ?: relativePath).orEmpty().substringAfterLast('.', "").lowercase()
            return ext in setOf("mp3", "wav", "ogg", "m4a", "flac", "aac", "opus")
        }

    val displayName: String
        get() = relativePath?.takeIf { it.isNotBlank() }
            ?: fileName?.takeIf { it.isNotBlank() }
            ?: "Unnamed file"

    val downloadFileName: String
        get() = fileName?.takeIf { it.isNotBlank() }
            ?: relativePath?.substringAfterLast('/')?.takeIf { it.isNotBlank() }
            ?: "k50i-drop-file"

    val badgeLabel: String
        get() {
            if (isText) return if (isUrl) "LINK" else "TEXT"
            if (isImage) return "IMG"
            if (isVideo) return "VID"
            if (isAudio) return "AUD"
            val name = downloadFileName.lowercase()
            return when {
                name.endsWith(".apk") -> "APK"
                name.endsWith(".pdf") -> "PDF"
                name.endsWith(".zip") || name.endsWith(".rar") || name.endsWith(".7z") || name.endsWith(".tar.gz") -> "ZIP"
                name.endsWith(".txt") || name.endsWith(".md") || name.endsWith(".json") || name.endsWith(".log") -> "DOC"
                else -> "FILE"
            }
        }
}

data class PresenceDevice(
    val id: String,
    val label: String,
    val isHost: Boolean = false,
)

data class HealthResponse(
    val ok: Boolean = false,
    val app: String = "",
    val version: String? = null,
)

data class PairedDeviceInfo(
    val id: String = "",
    val name: String = "",
)

data class AuthStatusResponse(
    val authenticated: Boolean = false,
    val isHost: Boolean = false,
    val locked: Boolean = false,
    val device: PairedDeviceInfo? = null,
)

data class PairResponse(
    val ok: Boolean = false,
    val device: PairedDeviceInfo? = null,
    val token: String? = null,
    val error: String? = null,
)

data class ItemsResponse(
    val items: List<FeedItem> = emptyList(),
    val inboxDir: String = "",
    val onlineDevices: List<PresenceDevice> = emptyList(),
)

data class UploadProgress(
    val uploadId: String,
    val fileName: String,
    val receivedBytes: Long,
    val totalBytes: Long,
    val sender: String = "",
    val isLocal: Boolean = true,
) {
    val fraction: Float
        get() = if (totalBytes > 0L) (receivedBytes.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f) else 0f

    val percent: Int
        get() = (fraction * 100f).toInt().coerceIn(0, 100)
}

data class ServerProfile(
    val id: String,
    val name: String,
    val url: String,
    val token: String? = null,
    val deviceName: String? = null,
    val lastConnectedAt: Long = 0L,
)

data class ProbeOutcome(
    val reachable: Boolean,
    val latencyMs: Long = -1L,
    val authenticated: Boolean = false,
    val appVersion: String? = null,
    val error: String? = null,
)

data class ProbeResult(
    val profile: ServerProfile,
    val reachable: Boolean,
    val latencyMs: Long = -1L,
    val authenticated: Boolean = false,
    val appVersion: String? = null,
    val error: String? = null,
)

data class AutoProbeSummary(
    val bestProfile: ServerProfile?,
    val results: List<ProbeResult>,
)

sealed interface WsEvent {
    data class Presence(val devices: List<PresenceDevice>) : WsEvent
    data class ItemAdded(val item: FeedItem) : WsEvent
    data class ItemDeleted(val id: String) : WsEvent
    data class UploadProgressEvent(val progress: UploadProgress) : WsEvent
    data class UploadDone(val uploadId: String, val count: Int) : WsEvent
}
