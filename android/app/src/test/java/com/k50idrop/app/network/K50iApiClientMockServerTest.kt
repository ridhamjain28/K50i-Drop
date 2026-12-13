package com.k50idrop.app.network

import kotlinx.coroutines.test.runTest
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class K50iApiClientMockServerTest {

    private lateinit var server: MockWebServer
    private lateinit var client: K50iApiClient

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
        client = K50iApiClient()
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    @Test
    fun `pairWithPin sends pin and deviceName and returns token`() = runTest {
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"ok":true,"device":{"id":"dev1","name":"Redmi K50i"},"token":"tok_abc"}""")
        )

        val baseUrl = server.url("/").toString().trimEnd('/')
        val resp = client.pairWithPin(baseUrl, "123456", "Redmi K50i")

        assertTrue(resp.ok)
        assertEquals("tok_abc", resp.token)
        assertEquals("Redmi K50i", resp.device?.name)

        val recorded = server.takeRequest()
        assertEquals("/api/pair", recorded.path)
        assertEquals("POST", recorded.method)
        val reqBody = recorded.body.readUtf8()
        assertTrue(reqBody.contains(""""pin":"123456""""))
        assertTrue(reqBody.contains(""""deviceName":"Redmi K50i""""))
    }

    @Test
    fun `fetchItems and sendText pass x-device-token header`() = runTest {
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"items":[],"inboxDir":"C:\\Inbox","onlineDevices":[]}""")
        )
        server.enqueue(
            MockResponse()
                .setResponseCode(201)
                .setBody("""{"item":{"id":"txt1","kind":"text","text":"hi pc","isUrl":false,"sender":"Redmi K50i","createdAt":"2026-12-13T12:00:00Z"}}""")
        )

        val baseUrl = server.url("/").toString().trimEnd('/')
        val itemsResp = client.fetchItems(baseUrl, "tok_abc")
        assertEquals("C:\\Inbox", itemsResp.inboxDir)

        val itemsReq = server.takeRequest()
        assertEquals("/api/items", itemsReq.path)
        assertEquals("tok_abc", itemsReq.getHeader("x-device-token"))

        val created = client.sendText(baseUrl, "tok_abc", "hi pc")
        assertEquals("hi pc", created.text)

        val textReq = server.takeRequest()
        assertEquals("/api/text", textReq.path)
        assertEquals("POST", textReq.method)
        assertEquals("tok_abc", textReq.getHeader("x-device-token"))
    }

    @Test
    fun `probeHealthAndAuth checks health and auth status`() = runTest {
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"ok":true,"app":"k50i-drop","version":"2.0.0"}""")
        )
        server.enqueue(
            MockResponse()
                .setResponseCode(200)
                .setBody("""{"authenticated":true,"isHost":false,"locked":false,"device":{"id":"d1","name":"Redmi K50i"}}""")
        )

        val baseUrl = server.url("/").toString().trimEnd('/')
        val outcome = client.probeHealthAndAuth(baseUrl, "tok_abc")
        assertTrue(outcome.reachable)
        assertTrue(outcome.authenticated)
        assertEquals("2.0.0", outcome.appVersion)

        assertEquals("/api/health", server.takeRequest().path)
        val authReq = server.takeRequest()
        assertEquals("/api/auth/status", authReq.path)
        assertEquals("tok_abc", authReq.getHeader("x-device-token"))
    }
}
