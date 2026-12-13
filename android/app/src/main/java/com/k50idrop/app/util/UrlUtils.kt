package com.k50idrop.app.util

import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.nio.charset.StandardCharsets

data class PairLink(
    val baseUrl: String,
    val pairToken: String,
)

object UrlUtils {

    private const val DEFAULT_PORT = 3456

    /**
     * Normalizes user-entered server URLs:
     * - Trims whitespace and trailing slashes
     * - Defaults missing scheme to http://
     * - For bare IP/hostnames without an explicit scheme or port, appends :3456
     * - Strips /pair... or /api/... suffix if someone pasted a full endpoint URL
     * - Returns "" for blank or non-http(s)/malformed URLs
     */
    fun normalizeUrl(raw: String, defaultPort: Int = DEFAULT_PORT): String {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return ""

        val hasExplicitScheme = trimmed.contains("://")
        val withScheme = if (hasExplicitScheme) {
            val schemeEnd = trimmed.indexOf("://")
            val scheme = trimmed.substring(0, schemeEnd).lowercase()
            if (scheme != "http" && scheme != "https") return ""
            scheme + trimmed.substring(schemeEnd)
        } else {
            "http://$trimmed"
        }

        val uri = try {
            URI(withScheme)
        } catch (_: Exception) {
            return ""
        }

        val scheme = uri.scheme?.lowercase() ?: return ""
        if (scheme != "http" && scheme != "https") return ""

        val host = uri.host?.takeIf { it.isNotBlank() } ?: return ""
        val formattedHost = if (host.contains(":") && !host.startsWith("[")) "[$host]" else host

        val effectivePort = when {
            uri.port != -1 -> uri.port
            !hasExplicitScheme && scheme == "http" && defaultPort > 0 -> defaultPort
            else -> -1
        }

        val authorityPort = if (effectivePort > 0) ":$effectivePort" else ""

        val rawPath = uri.rawPath.orEmpty().trimEnd('/')
        val cleanPath = when {
            rawPath.isEmpty() || rawPath == "/" -> ""
            rawPath.equals("/pair", ignoreCase = true) -> ""
            rawPath.startsWith("/api/", ignoreCase = true) -> ""
            rawPath.equals("/ws", ignoreCase = true) -> ""
            else -> rawPath
        }

        return "$scheme://$formattedHost$authorityPort$cleanPath"
    }

    /**
     * Parses a QR or pasted pairing URL such as:
     * - http://10.10.0.159:3456/pair?t=abcd1234
     * - 100.88.12.4:3456/pair?t=abcd1234
     * - k50idrop://pair?url=http://10.10.0.159:3456&t=abcd1234
     */
    fun parsePairLink(raw: String): PairLink? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return null

        val candidate = when {
            trimmed.startsWith("k50idrop://", ignoreCase = true) -> trimmed
            trimmed.contains("://") -> trimmed
            else -> "http://$trimmed"
        }

        val uri = try {
            URI(candidate)
        } catch (_: Exception) {
            return null
        }

        val queryParams = parseQuery(uri.rawQuery.orEmpty())
        val token = queryParams["t"]?.takeIf { it.isNotBlank() }
            ?: queryParams["pairToken"]?.takeIf { it.isNotBlank() }
            ?: return null

        if (uri.scheme.equals("k50idrop", ignoreCase = true)) {
            val targetUrl = queryParams["url"]?.let { normalizeUrl(it) }.orEmpty()
            if (targetUrl.isEmpty()) return null
            return PairLink(baseUrl = targetUrl, pairToken = token)
        }

        val scheme = uri.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") return null
        val host = uri.host?.takeIf { it.isNotBlank() } ?: return null
        val formattedHost = if (host.contains(":") && !host.startsWith("[")) "[$host]" else host
        val portSuffix = if (uri.port > 0) ":${uri.port}" else ""

        return PairLink(
            baseUrl = "$scheme://$formattedHost$portSuffix",
            pairToken = token,
        )
    }

    fun toWebSocketUrl(baseUrl: String, token: String): String {
        val normalized = normalizeUrl(baseUrl)
        if (normalized.isEmpty()) return ""
        val wsBase = when {
            normalized.startsWith("https://") -> "wss://" + normalized.removePrefix("https://")
            normalized.startsWith("http://") -> "ws://" + normalized.removePrefix("http://")
            else -> return ""
        }
        val encodedToken = URLEncoder.encode(token, StandardCharsets.UTF_8.name())
            .replace("+", "%20")
        return "$wsBase/ws?token=$encodedToken"
    }

    fun isValidHttpUrl(raw: String): Boolean = normalizeUrl(raw).isNotEmpty()

    fun isTailscaleIp(hostOrUrl: String): Boolean {
        val host = if (hostOrUrl.contains("://")) {
            try {
                URI(hostOrUrl).host.orEmpty()
            } catch (_: Exception) {
                ""
            }
        } else {
            hostOrUrl.substringBefore(':').trim()
        }
        val parts = host.split('.')
        if (parts.size != 4) return false
        val a = parts[0].toIntOrNull() ?: return false
        val b = parts[1].toIntOrNull() ?: return false
        val c = parts[2].toIntOrNull() ?: return false
        val d = parts[3].toIntOrNull() ?: return false
        return a == 100 && b in 64..127 && c in 0..255 && d in 0..255
    }

    private fun parseQuery(rawQuery: String): Map<String, String> {
        if (rawQuery.isBlank()) return emptyMap()
        val result = linkedMapOf<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isEmpty()) continue
            val idx = pair.indexOf('=')
            val key = if (idx >= 0) pair.substring(0, idx) else pair
            val value = if (idx >= 0) pair.substring(idx + 1) else ""
            val decodedKey = URLDecoder.decode(key, StandardCharsets.UTF_8.name())
            val decodedValue = URLDecoder.decode(value, StandardCharsets.UTF_8.name())
            if (decodedKey.isNotEmpty()) {
                result[decodedKey] = decodedValue
            }
        }
        return result
    }
}
