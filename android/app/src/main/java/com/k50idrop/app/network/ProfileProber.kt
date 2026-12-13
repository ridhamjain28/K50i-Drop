package com.k50idrop.app.network

import com.k50idrop.app.model.AutoProbeSummary
import com.k50idrop.app.model.ProbeOutcome
import com.k50idrop.app.model.ProbeResult
import com.k50idrop.app.model.ServerProfile
import com.k50idrop.app.util.UrlUtils
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope

fun interface ProfileHealthChecker {
    suspend fun check(baseUrl: String, token: String?): ProbeOutcome
}

class ProfileProber(
    private val checker: ProfileHealthChecker,
) {
    /**
     * Probes all profiles concurrently and selects the best reachable profile.
     * Selection preference:
     * 1. Reachable profiles only
     * 2. Authenticated profiles (valid stored/shared token) ahead of unauthenticated ones
     * 3. Lowest measured latencyMs
     * 4. Original list index as tie-breaker
     */
    suspend fun probeAll(
        profiles: List<ServerProfile>,
        sharedToken: String? = null,
    ): AutoProbeSummary = coroutineScope {
        if (profiles.isEmpty()) {
            return@coroutineScope AutoProbeSummary(bestProfile = null, results = emptyList())
        }

        val indexedResults = profiles.mapIndexed { index, profile ->
            async {
                val normalizedUrl = UrlUtils.normalizeUrl(profile.url)
                if (normalizedUrl.isEmpty()) {
                    index to ProbeResult(
                        profile = profile,
                        reachable = false,
                        error = "Invalid URL",
                    )
                } else {
                    val effectiveToken = profile.token?.takeIf { it.isNotBlank() } ?: sharedToken
                    val outcome = try {
                        checker.check(normalizedUrl, effectiveToken)
                    } catch (e: Exception) {
                        ProbeOutcome(
                            reachable = false,
                            error = e.message ?: "Probe failed",
                        )
                    }
                    index to ProbeResult(
                        profile = profile.copy(url = normalizedUrl),
                        reachable = outcome.reachable,
                        latencyMs = outcome.latencyMs,
                        authenticated = outcome.authenticated,
                        appVersion = outcome.appVersion,
                        error = outcome.error,
                    )
                }
            }
        }.awaitAll()

        val results = indexedResults.map { it.second }

        val best = indexedResults
            .filter { (_, res) -> res.reachable }
            .minWithOrNull(
                compareByDescending<Pair<Int, ProbeResult>> { it.second.authenticated }
                    .thenBy { if (it.second.latencyMs >= 0L) it.second.latencyMs else Long.MAX_VALUE }
                    .thenBy { it.first }
            )
            ?.second
            ?.profile

        AutoProbeSummary(bestProfile = best, results = results)
    }
}
