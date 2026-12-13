package com.k50idrop.app.util

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UrlUtilsTest {

    @Test
    fun `normalizeUrl handles bare ip and appends default port`() {
        assertEquals("http://100.88.12.4:3456", UrlUtils.normalizeUrl("100.88.12.4"))
        assertEquals("http://10.10.0.159:3456", UrlUtils.normalizeUrl("  10.10.0.159:3456/  "))
    }

    @Test
    fun `normalizeUrl normalizes uppercase scheme and trailing slashes`() {
        assertEquals("http://192.168.1.25:3456", UrlUtils.normalizeUrl("HTTP://192.168.1.25:3456///"))
        assertEquals("https://drop.example.com", UrlUtils.normalizeUrl("HTTPS://drop.example.com/"))
        assertEquals("http://localhost:8080", UrlUtils.normalizeUrl("http://localhost:8080/"))
    }

    @Test
    fun `normalizeUrl strips endpoint suffixes like pair and api`() {
        assertEquals(
            "http://10.10.0.159:3456",
            UrlUtils.normalizeUrl("http://10.10.0.159:3456/pair?t=secret"),
        )
        assertEquals(
            "http://10.10.0.159:3456",
            UrlUtils.normalizeUrl("http://10.10.0.159:3456/api/health"),
        )
        assertEquals(
            "http://10.10.0.159:3456",
            UrlUtils.normalizeUrl("http://10.10.0.159:3456/ws"),
        )
    }

    @Test
    fun `normalizeUrl rejects blank and unsupported schemes`() {
        assertEquals("", UrlUtils.normalizeUrl(""))
        assertEquals("", UrlUtils.normalizeUrl("   "))
        assertEquals("", UrlUtils.normalizeUrl("ftp://192.168.1.1:21"))
        assertEquals("", UrlUtils.normalizeUrl("javascript:alert(1)"))
    }

    @Test
    fun `parsePairLink extracts baseUrl and token from QR URLs`() {
        val link1 = UrlUtils.parsePairLink("http://10.10.0.159:3456/pair?t=abc123")
        assertNotNull(link1)
        assertEquals("http://10.10.0.159:3456", link1?.baseUrl)
        assertEquals("abc123", link1?.pairToken)

        val link2 = UrlUtils.parsePairLink("100.80.1.9:3456/pair?t=ts_token%2B1")
        assertNotNull(link2)
        assertEquals("http://100.80.1.9:3456", link2?.baseUrl)
        assertEquals("ts_token+1", link2?.pairToken)

        val link3 = UrlUtils.parsePairLink("k50idrop://pair?url=http://192.168.1.8:3456&t=deep42")
        assertNotNull(link3)
        assertEquals("http://192.168.1.8:3456", link3?.baseUrl)
        assertEquals("deep42", link3?.pairToken)

        assertNull(UrlUtils.parsePairLink("http://10.10.0.159:3456/pair"))
        assertNull(UrlUtils.parsePairLink("http://10.10.0.159:3456/pair?t="))
        assertNull(UrlUtils.parsePairLink("not a link"))
    }

    @Test
    fun `toWebSocketUrl converts http and https with encoded token`() {
        assertEquals(
            "ws://10.10.0.159:3456/ws?token=abc%20123",
            UrlUtils.toWebSocketUrl("http://10.10.0.159:3456/", "abc 123"),
        )
        assertEquals(
            "wss://drop.example.com/ws?token=tok123",
            UrlUtils.toWebSocketUrl("https://drop.example.com", "tok123"),
        )
        assertEquals("", UrlUtils.toWebSocketUrl("", "tok"))
    }

    @Test
    fun `isTailscaleIp detects 100_64_0_0_slash_10 range`() {
        assertTrue(UrlUtils.isTailscaleIp("http://100.64.0.1:3456"))
        assertTrue(UrlUtils.isTailscaleIp("100.127.255.254:3456"))
        assertFalse(UrlUtils.isTailscaleIp("http://100.63.1.1:3456"))
        assertFalse(UrlUtils.isTailscaleIp("http://192.168.1.10:3456"))
    }
}
