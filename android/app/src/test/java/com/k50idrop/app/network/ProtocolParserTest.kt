package com.k50idrop.app.network

import com.k50idrop.app.model.FeedFilter
import com.k50idrop.app.model.FeedItem
import com.k50idrop.app.model.ServerProfile
import com.k50idrop.app.model.WsEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProtocolParserTest {

    @Test
    fun `parseHealthResponse supports node and rust payloads`() {
        val node = ProtocolParser.parseHealthResponse("""{"ok":true,"app":"k50i-drop"}""")
        assertNotNull(node)
        assertTrue(node!!.ok)
        assertEquals("k50i-drop", node.app)
        assertNull(node.version)

        val rust = ProtocolParser.parseHealthResponse("""{"ok":true,"app":"k50i-drop","version":"2.0.0"}""")
        assertNotNull(rust)
        assertTrue(rust!!.ok)
        assertEquals("2.0.0", rust.version)

        assertNull(ProtocolParser.parseHealthResponse("not json"))
    }

    @Test
    fun `parseItemsResponse parses file text and presence`() {
        val json = """
            {
              "items": [
                {
                  "id": "f1",
                  "kind": "file",
                  "fileName": "photo.jpg",
                  "relativePath": "Trip/photo.jpg",
                  "mimeType": "image/jpeg",
                  "size": 2048,
                  "sender": "Windows PC",
                  "createdAt": "2026-12-13T10:15:30Z"
                },
                {
                  "id": "t1",
                  "kind": "text",
                  "text": "https://example.com/docs",
                  "isUrl": true,
                  "sender": "Redmi K50i",
                  "createdAt": "2026-12-13T10:16:00Z"
                }
              ],
              "inboxDir": "C:\\Users\\user\\Downloads\\K50i-Drop",
              "onlineDevices": [
                {"id": "host", "label": "Windows PC (Host)", "isHost": true},
                {"id": "dev1", "label": "Redmi K50i", "isHost": false}
              ]
            }
        """.trimIndent()

        val parsed = ProtocolParser.parseItemsResponse(json)
        assertEquals(2, parsed.items.size)
        assertEquals("C:\\Users\\user\\Downloads\\K50i-Drop", parsed.inboxDir)
        assertEquals(2, parsed.onlineDevices.size)

        val fileItem = parsed.items[0]
        assertTrue(fileItem.isFile)
        assertTrue(fileItem.isImage)
        assertFalse(fileItem.isVideo)
        assertEquals("IMG", fileItem.badgeLabel)
        assertEquals("Trip/photo.jpg", fileItem.displayName)
        assertEquals("photo.jpg", fileItem.downloadFileName)
        assertEquals(2048L, fileItem.size)

        val textItem = parsed.items[1]
        assertTrue(textItem.isText)
        assertTrue(textItem.isUrl)
        assertEquals("LINK", textItem.badgeLabel)
    }

    @Test
    fun `filterItems filters All Files Media and Text accurately`() {
        val items = listOf(
            FeedItem(id = "1", kind = "file", fileName = "pic.png", mimeType = "image/png"),
            FeedItem(id = "2", kind = "file", fileName = "clip.mp4", mimeType = "video/mp4"),
            FeedItem(id = "3", kind = "file", fileName = "doc.pdf", mimeType = "application/pdf"),
            FeedItem(id = "4", kind = "text", text = "hello", isUrl = false),
        )

        assertEquals(4, ProtocolParser.filterItems(items, FeedFilter.ALL).size)
        assertEquals(3, ProtocolParser.filterItems(items, FeedFilter.FILES).size)
        assertEquals(2, ProtocolParser.filterItems(items, FeedFilter.MEDIA).size)
        assertEquals(1, ProtocolParser.filterItems(items, FeedFilter.TEXT).size)
    }

    @Test
    fun `parseWsMessage handles all live protocol events`() {
        val presence = ProtocolParser.parseWsMessage(
            """{"type":"presence","payload":[{"id":"host","label":"Windows PC (Host)","isHost":true}]}"""
        ) as? WsEvent.Presence
        assertNotNull(presence)
        assertEquals(1, presence!!.devices.size)
        assertTrue(presence.devices[0].isHost)

        val added = ProtocolParser.parseWsMessage(
            """{"type":"item:added","payload":{"id":"x1","kind":"text","text":"OTP 991234","isUrl":false,"sender":"Windows PC","createdAt":"2026-12-13T11:00:00Z"}}"""
        ) as? WsEvent.ItemAdded
        assertNotNull(added)
        assertEquals("OTP 991234", added!!.item.text)

        val deleted = ProtocolParser.parseWsMessage(
            """{"type":"item:deleted","payload":{"id":"x1"}}"""
        ) as? WsEvent.ItemDeleted
        assertNotNull(deleted)
        assertEquals("x1", deleted!!.id)

        val progress = ProtocolParser.parseWsMessage(
            """{"type":"upload:progress","payload":{"uploadId":"u1","fileName":"video.mp4","receivedBytes":512,"totalBytes":1024,"sender":"Windows PC"}}"""
        ) as? WsEvent.UploadProgressEvent
        assertNotNull(progress)
        assertEquals(50, progress!!.progress.percent)

        val done = ProtocolParser.parseWsMessage(
            """{"type":"upload:done","payload":{"uploadId":"u1","count":2}}"""
        ) as? WsEvent.UploadDone
        assertNotNull(done)
        assertEquals(2, done!!.count)

        assertNull(ProtocolParser.parseWsMessage("""{"type":"unknown","payload":{}}"""))
        assertNull(ProtocolParser.parseWsMessage("bad-json"))
    }

    @Test
    fun `profiles serialization roundtrips cleanly and formatBytes formats units`() {
        val list = listOf(
            ServerProfile(id = "1", name = "Home", url = "http://192.168.1.5:3456", token = "tok"),
            ServerProfile(id = "2", name = "Tailscale", url = "http://100.64.1.2:3456"),
        )
        val raw = ProtocolParser.serializeProfiles(list)
        val decoded = ProtocolParser.deserializeProfiles(raw)
        assertEquals(2, decoded.size)
        assertEquals("Home", decoded[0].name)
        assertEquals("tok", decoded[0].token)
        assertEquals("http://100.64.1.2:3456", decoded[1].url)

        assertEquals("512 B", ProtocolParser.formatBytes(512))
        assertEquals("2.0 KB", ProtocolParser.formatBytes(2048))
        assertEquals("1.5 MB", ProtocolParser.formatBytes((1.5 * 1024 * 1024).toLong()))
    }
}
