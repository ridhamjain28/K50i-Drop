package com.k50idrop.app.data

import android.content.Context
import android.os.Build
import com.k50idrop.app.model.ServerProfile
import com.k50idrop.app.network.ProtocolParser
import com.k50idrop.app.util.UrlUtils
import java.util.UUID

class ProfileRepository(context: Context) {

    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    fun loadProfiles(): List<ServerProfile> {
        val raw = prefs.getString(KEY_PROFILES, null)
        val parsed = ProtocolParser.deserializeProfiles(raw)
        if (parsed.isNotEmpty()) return parsed

        // Migrate legacy v1 prefs if present
        val legacyUrl = prefs.getString(KEY_LEGACY_URL, null)?.let { UrlUtils.normalizeUrl(it) }.orEmpty()
        val legacyToken = prefs.getString(KEY_LEGACY_TOKEN, null)?.takeIf { it.isNotBlank() }
        if (legacyUrl.isNotEmpty()) {
            val migrated = listOf(
                ServerProfile(
                    id = UUID.randomUUID().toString(),
                    name = inferProfileName(legacyUrl),
                    url = legacyUrl,
                    token = legacyToken,
                    deviceName = loadDeviceName(),
                )
            )
            saveProfiles(migrated)
            setActiveProfileId(migrated.first().id)
            if (legacyToken != null) {
                setSharedToken(legacyToken)
            }
            return migrated
        }

        return emptyList()
    }

    fun saveProfiles(profiles: List<ServerProfile>) {
        prefs.edit()
            .putString(KEY_PROFILES, ProtocolParser.serializeProfiles(profiles))
            .apply()
    }

    fun getActiveProfileId(): String? = prefs.getString(KEY_ACTIVE_PROFILE_ID, null)

    fun setActiveProfileId(id: String?) {
        prefs.edit().putString(KEY_ACTIVE_PROFILE_ID, id).apply()
    }

    fun getSharedToken(): String? {
        return prefs.getString(KEY_SHARED_TOKEN, null)?.takeIf { it.isNotBlank() }
            ?: prefs.getString(KEY_LEGACY_TOKEN, null)?.takeIf { it.isNotBlank() }
    }

    fun setSharedToken(token: String?) {
        prefs.edit().putString(KEY_SHARED_TOKEN, token).apply()
    }

    fun loadDeviceName(): String {
        val saved = prefs.getString(KEY_DEVICE_NAME, null)?.takeIf { it.isNotBlank() }
        if (saved != null) return saved
        return defaultDeviceName()
    }

    fun saveDeviceName(name: String) {
        val clean = name.trim().take(48)
        if (clean.isNotEmpty()) {
            prefs.edit().putString(KEY_DEVICE_NAME, clean).apply()
        }
    }

    fun defaultDeviceName(): String {
        val model = Build.MODEL.orEmpty()
        val mfg = Build.MANUFACTURER.orEmpty()
        val combined = "$mfg $model".trim()
        val lower = combined.lowercase()
        return when {
            lower.contains("22041216i") || lower.contains("k50i") -> "Redmi K50i"
            combined.isNotBlank() -> combined.replaceFirstChar { it.uppercase() }
            else -> "Redmi K50i"
        }
    }

    fun upsertPairedProfile(
        baseUrl: String,
        token: String,
        deviceName: String,
        preferredName: String? = null,
    ): Pair<List<ServerProfile>, ServerProfile> {
        val normalized = UrlUtils.normalizeUrl(baseUrl)
        val current = loadProfiles().toMutableList()
        val activeId = getActiveProfileId()

        val existingIdx = current.indexOfFirst { UrlUtils.normalizeUrl(it.url) == normalized }
            .takeIf { it >= 0 }
            ?: current.indexOfFirst { it.id == activeId && it.url.isBlank() }

        val now = System.currentTimeMillis()
        val savedProfile = if (existingIdx >= 0) {
            val prev = current[existingIdx]
            prev.copy(
                name = preferredName?.takeIf { it.isNotBlank() } ?: prev.name,
                url = normalized,
                token = token,
                deviceName = deviceName,
                lastConnectedAt = now,
            ).also { current[existingIdx] = it }
        } else {
            ServerProfile(
                id = UUID.randomUUID().toString(),
                name = preferredName?.takeIf { it.isNotBlank() } ?: inferProfileName(normalized),
                url = normalized,
                token = token,
                deviceName = deviceName,
                lastConnectedAt = now,
            ).also { current.add(0, it) }
        }

        // Also update shared token and keep legacy prefs synced for seamless fallback
        setSharedToken(token)
        saveDeviceName(deviceName)
        saveProfiles(current)
        setActiveProfileId(savedProfile.id)
        prefs.edit()
            .putString(KEY_LEGACY_URL, normalized)
            .putString(KEY_LEGACY_TOKEN, token)
            .apply()

        return current to savedProfile
    }

    fun clearAuthTokens(): List<ServerProfile> {
        val cleared = loadProfiles().map { it.copy(token = null) }
        saveProfiles(cleared)
        setSharedToken(null)
        prefs.edit().remove(KEY_LEGACY_TOKEN).apply()
        return cleared
    }

    fun inferProfileName(url: String): String {
        return when {
            UrlUtils.isTailscaleIp(url) -> "Tailscale PC"
            url.contains("192.168.43.") || url.contains("192.168.137.") -> "Hotspot PC"
            else -> "Home / LAN PC"
        }
    }

    companion object {
        private const val PREFS_NAME = "k50i_drop_prefs"
        private const val KEY_PROFILES = "server_profiles_json"
        private const val KEY_ACTIVE_PROFILE_ID = "active_profile_id"
        private const val KEY_SHARED_TOKEN = "shared_device_token"
        private const val KEY_DEVICE_NAME = "device_name"
        private const val KEY_LEGACY_URL = "server_url"
        private const val KEY_LEGACY_TOKEN = "device_token"
    }
}
