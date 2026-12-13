package com.k50idrop.app.network

import com.google.gson.Gson
import com.google.gson.JsonElement
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.google.gson.reflect.TypeToken
import com.k50idrop.app.model.AuthStatusResponse
import com.k50idrop.app.model.FeedFilter
import com.k50idrop.app.model.FeedItem
import com.k50idrop.app.model.HealthResponse
import com.k50idrop.app.model.ItemsResponse
import com.k50idrop.app.model.PairResponse
import com.k50idrop.app.model.PairedDeviceInfo
import com.k50idrop.app.model.PresenceDevice
import com.k50idrop.app.model.ServerProfile
import com.k50idrop.app.model.UploadProgress
import com.k50idrop.app.model.WsEvent
import java.util.Locale

object ProtocolParser {

    private val gson = Gson()
    private val profileListType = object : TypeToken<List<ServerProfile>>() {}.type

    fun parseHealthResponse(json: String): HealthResponse? {
        return try {
            val obj = JsonParser.parseString(json).asJsonObject
            HealthResponse(
                ok = obj.optBoolean("ok", false),
                app = obj.optString("app").orEmpty(),
                version = obj.optString("version"),
            )
        } catch (_: Exception) {
            null
        }
    }

    fun parseAuthStatusResponse(json: String): AuthStatusResponse {
        return try {
            val obj = JsonParser.parseString(json).asJsonObject
            val devObj = obj.optObject("device")
            val dev = devObj?.let {
                PairedDeviceInfo(
                    id = it.optString("id").orEmpty(),
                    name = it.optString("name").orEmpty(),
                )
            }
            AuthStatusResponse(
                authenticated = obj.optBoolean("authenticated", false),
                isHost = obj.optBoolean("isHost", false),
                locked = obj.optBoolean("locked", false),
                device = dev,
            )
        } catch (_: Exception) {
            AuthStatusResponse()
        }
    }

    fun parsePairResponse(json: String): PairResponse {
        val obj = JsonParser.parseString(json).asJsonObject
        val devObj = obj.optObject("device")
        return PairResponse(
            ok = obj.optBoolean("ok", false),
            device = devObj?.let {
                PairedDeviceInfo(
                    id = it.optString("id").orEmpty(),
                    name = it.optString("name").orEmpty(),
                )
            },
            token = obj.optString("token"),
            error = obj.optString("error"),
        )
    }

    fun parseItemsResponse(json: String): ItemsResponse {
        val obj = JsonParser.parseString(json).asJsonObject
        val items = mutableListOf<FeedItem>()
        val itemsArray = obj.optArray("items")
        if (itemsArray != null) {
            for (elem in itemsArray) {
                parseFeedItem(elem)?.let(items::add)
            }
        }

        val devices = parsePresenceList(obj.optArray("onlineDevices"))
        return ItemsResponse(
            items = items,
            inboxDir = obj.optString("inboxDir").orEmpty(),
            onlineDevices = devices,
        )
    }

    fun parseUploadResponse(json: String): List<FeedItem> {
        val obj = JsonParser.parseString(json).asJsonObject
        val arr = obj.optArray("items") ?: return emptyList()
        return arr.mapNotNull { parseFeedItem(it) }
    }

    fun parseTextCreatedResponse(json: String): FeedItem? {
        val obj = JsonParser.parseString(json).asJsonObject
        val itemObj = obj.optObject("item") ?: return null
        return parseFeedItem(itemObj)
    }

    fun parseFeedItem(json: String): FeedItem? {
        return try {
            parseFeedItem(JsonParser.parseString(json))
        } catch (_: Exception) {
            null
        }
    }

    fun parseFeedItem(element: JsonElement?): FeedItem? {
        if (element == null || !element.isJsonObject) return null
        val obj = element.asJsonObject
        val id = obj.optString("id")?.takeIf { it.isNotBlank() } ?: return null
        val kind = obj.optString("kind")?.takeIf { it.isNotBlank() } ?: return null
        return FeedItem(
            id = id,
            kind = kind,
            sender = obj.optString("sender") ?: "Device",
            createdAt = obj.optString("createdAt").orEmpty(),
            text = obj.optString("text"),
            isUrl = obj.optBoolean("isUrl", false),
            fileName = obj.optString("fileName"),
            relativePath = obj.optString("relativePath"),
            mimeType = obj.optString("mimeType"),
            size = obj.optLong("size", 0L),
        )
    }

    fun parseWsMessage(json: String): WsEvent? {
        return try {
            val obj = JsonParser.parseString(json).asJsonObject
            val type = obj.optString("type") ?: return null
            val payload = obj.get("payload")
            when (type) {
                "presence" -> {
                    val arr = if (payload != null && payload.isJsonArray) payload.asJsonArray else null
                    WsEvent.Presence(parsePresenceList(arr))
                }
                "item:added" -> {
                    val item = parseFeedItem(payload) ?: return null
                    WsEvent.ItemAdded(item)
                }
                "item:deleted" -> {
                    val pObj = if (payload != null && payload.isJsonObject) payload.asJsonObject else return null
                    val id = pObj.optString("id")?.takeIf { it.isNotBlank() } ?: return null
                    WsEvent.ItemDeleted(id)
                }
                "upload:progress" -> {
                    val pObj = if (payload != null && payload.isJsonObject) payload.asJsonObject else return null
                    WsEvent.UploadProgressEvent(
                        UploadProgress(
                            uploadId = pObj.optString("uploadId").orEmpty(),
                            fileName = pObj.optString("fileName") ?: "File",
                            receivedBytes = pObj.optLong("receivedBytes", 0L),
                            totalBytes = pObj.optLong("totalBytes", 0L),
                            sender = pObj.optString("sender").orEmpty(),
                            isLocal = false,
                        )
                    )
                }
                "upload:done" -> {
                    val pObj = if (payload != null && payload.isJsonObject) payload.asJsonObject else null
                    WsEvent.UploadDone(
                        uploadId = pObj?.optString("uploadId").orEmpty(),
                        count = pObj?.optInt("count", 0) ?: 0,
                    )
                }
                else -> null
            }
        } catch (_: Exception) {
            null
        }
    }

    fun parseErrorMessage(body: String?, fallbackStatus: Int): String {
        if (!body.isNullOrBlank()) {
            try {
                val obj = JsonParser.parseString(body).asJsonObject
                val err = obj.optString("error")?.takeIf { it.isNotBlank() }
                if (err != null) return err
            } catch (_: Exception) {
                // Non-JSON error body
            }
        }
        return "Request failed (HTTP $fallbackStatus)"
    }

    fun filterItems(items: List<FeedItem>, filter: FeedFilter): List<FeedItem> {
        return when (filter) {
            FeedFilter.ALL -> items
            FeedFilter.TEXT -> items.filter { it.isText }
            FeedFilter.MEDIA -> items.filter { it.isFile && (it.isImage || it.isVideo) }
            FeedFilter.FILES -> items.filter { it.isFile }
        }
    }

    fun formatBytes(bytes: Long): String {
        if (bytes < 1024L) return "${bytes.coerceAtLeast(0L)} B"
        val units = arrayOf("KB", "MB", "GB", "TB")
        var value = bytes.toDouble() / 1024.0
        var idx = 0
        while (value >= 1024.0 && idx < units.lastIndex) {
            value /= 1024.0
            idx += 1
        }
        return String.format(Locale.US, "%.1f %s", value, units[idx])
    }

    fun serializeProfiles(profiles: List<ServerProfile>): String = gson.toJson(profiles)

    fun deserializeProfiles(json: String?): List<ServerProfile> {
        if (json.isNullOrBlank()) return emptyList()
        return try {
            gson.fromJson<List<ServerProfile>>(json, profileListType).orEmpty()
                .filter { it.id.isNotBlank() && it.name.isNotBlank() }
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun parsePresenceList(array: com.google.gson.JsonArray?): List<PresenceDevice> {
        if (array == null) return emptyList()
        val list = mutableListOf<PresenceDevice>()
        for (elem in array) {
            if (!elem.isJsonObject) continue
            val obj = elem.asJsonObject
            val id = obj.optString("id").orEmpty()
            val label = obj.optString("label")?.takeIf { it.isNotBlank() } ?: continue
            list.add(
                PresenceDevice(
                    id = id.ifBlank { label },
                    label = label,
                    isHost = obj.optBoolean("isHost", false),
                )
            )
        }
        return list
    }

    private fun JsonObject.optString(key: String): String? {
        val elem = get(key) ?: return null
        if (elem.isJsonNull) return null
        return try {
            elem.asString
        } catch (_: Exception) {
            null
        }
    }

    private fun JsonObject.optBoolean(key: String, default: Boolean): Boolean {
        val elem = get(key) ?: return default
        if (elem.isJsonNull) return default
        return try {
            elem.asBoolean
        } catch (_: Exception) {
            default
        }
    }

    private fun JsonObject.optLong(key: String, default: Long): Long {
        val elem = get(key) ?: return default
        if (elem.isJsonNull) return default
        return try {
            elem.asLong
        } catch (_: Exception) {
            default
        }
    }

    private fun JsonObject.optInt(key: String, default: Int): Int {
        val elem = get(key) ?: return default
        if (elem.isJsonNull) return default
        return try {
            elem.asInt
        } catch (_: Exception) {
            default
        }
    }

    private fun JsonObject.optObject(key: String): JsonObject? {
        val elem = get(key) ?: return null
        return if (elem.isJsonObject) elem.asJsonObject else null
    }

    private fun JsonObject.optArray(key: String): com.google.gson.JsonArray? {
        val elem = get(key) ?: return null
        return if (elem.isJsonArray) elem.asJsonArray else null
    }
}
