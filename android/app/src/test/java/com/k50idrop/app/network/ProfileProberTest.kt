package com.k50idrop.app.network

import com.k50idrop.app.model.ProbeOutcome
import com.k50idrop.app.model.ServerProfile
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProfileProberTest {

    @Test
    fun `probeAll picks lowest latency reachable profile`() = runTest {
        val home = ServerProfile(id = "home", name = "Home Wi-Fi", url = "http://192.168.1.50:3456")
        val hostel = ServerProfile(id = "hostel", name = "Hostel Wi-Fi", url = "http://10.10.0.159:3456")
        val tailscale = ServerProfile(id = "ts", name = "Tailscale", url = "100.88.12.4")

        val prober = ProfileProber { url, _ ->
            when (url) {
                "http://192.168.1.50:3456" -> ProbeOutcome(reachable = false, error = "Timeout")
                "http://10.10.0.159:3456" -> ProbeOutcome(reachable = true, latencyMs = 45, authenticated = true)
                "http://100.88.12.4:3456" -> ProbeOutcome(reachable = true, latencyMs = 12, authenticated = true)
                else -> ProbeOutcome(reachable = false)
            }
        }

        val summary = prober.probeAll(listOf(home, hostel, tailscale), sharedToken = "tok123")
        assertNotNull(summary.bestProfile)
        assertEquals("ts", summary.bestProfile?.id)
        assertEquals("http://100.88.12.4:3456", summary.bestProfile?.url)
        assertEquals(3, summary.results.size)
        assertFalse(summary.results[0].reachable)
        assertTrue(summary.results[1].reachable)
        assertTrue(summary.results[2].reachable)
    }

    @Test
    fun `probeAll prefers authenticated profile over faster unauthenticated profile`() = runTest {
        val unauthFast = ServerProfile(id = "p1", name = "Other PC", url = "http://192.168.1.2:3456")
        val authPaired = ServerProfile(id = "p2", name = "My PC", url = "http://100.90.1.2:3456", token = "secret")

        val prober = ProfileProber { url, token ->
            when (url) {
                "http://192.168.1.2:3456" -> ProbeOutcome(reachable = true, latencyMs = 3, authenticated = false)
                "http://100.90.1.2:3456" -> ProbeOutcome(
                    reachable = true,
                    latencyMs = 28,
                    authenticated = token == "secret",
                )
                else -> ProbeOutcome(reachable = false)
            }
        }

        val summary = prober.probeAll(listOf(unauthFast, authPaired))
        assertEquals("p2", summary.bestProfile?.id)
    }

    @Test
    fun `probeAll handles empty list and invalid URLs gracefully`() = runTest {
        val prober = ProfileProber { _, _ -> ProbeOutcome(reachable = true, latencyMs = 5) }

        val emptySummary = prober.probeAll(emptyList())
        assertNull(emptySummary.bestProfile)
        assertTrue(emptySummary.results.isEmpty())

        val bad = ServerProfile(id = "bad", name = "Bad", url = "ftp://invalid")
        val badSummary = prober.probeAll(listOf(bad))
        assertNull(badSummary.bestProfile)
        assertEquals(1, badSummary.results.size)
        assertFalse(badSummary.results[0].reachable)
        assertEquals("Invalid URL", badSummary.results[0].error)
    }

    @Test
    fun `probeAll breaks latency ties by list order and handles exceptions`() = runTest {
        val p1 = ServerProfile(id = "first", name = "First", url = "http://10.0.0.1:3456")
        val p2 = ServerProfile(id = "second", name = "Second", url = "http://10.0.0.2:3456")
        val p3 = ServerProfile(id = "boom", name = "Boom", url = "http://10.0.0.3:3456")

        val prober = ProfileProber { url, _ ->
            delay(5)
            when (url) {
                "http://10.0.0.3:3456" -> throw RuntimeException("Socket failure")
                else -> ProbeOutcome(reachable = true, latencyMs = 10, authenticated = true)
            }
        }

        val summary = prober.probeAll(listOf(p1, p2, p3), sharedToken = "tok")
        assertEquals("first", summary.bestProfile?.id)
        assertFalse(summary.results[2].reachable)
        assertEquals("Socket failure", summary.results[2].error)
    }
}
