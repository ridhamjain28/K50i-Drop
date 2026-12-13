package com.k50idrop.app.ui

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.k50idrop.app.data.DocumentTreeHelper
import com.k50idrop.app.data.ProfileRepository
import com.k50idrop.app.model.ConnectionState
import com.k50idrop.app.model.FeedFilter
import com.k50idrop.app.model.FeedItem
import com.k50idrop.app.model.PresenceDevice
import com.k50idrop.app.model.ProbeResult
import com.k50idrop.app.model.ServerProfile
import com.k50idrop.app.model.UploadProgress
import com.k50idrop.app.model.WsEvent
import com.k50idrop.app.network.ApiException
import com.k50idrop.app.network.DownloadResult
import com.k50idrop.app.network.K50iApiClient
import com.k50idrop.app.network.ProfileHealthChecker
import com.k50idrop.app.network.ProfileProber
import com.k50idrop.app.network.ProtocolParser
import com.k50idrop.app.network.UploadSource
import com.k50idrop.app.network.WsCallbacks
import com.k50idrop.app.util.UrlUtils
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.WebSocket
import java.io.IOException
import java.util.UUID

enum class AppTab(val label: String) {
    TRANSFER("Transfer & Feed"),
    NETWORKS("Pair & Networks"),
}

data class PendingSharePayload(
    val uris: List<Uri>,
    val text: String?,
) {
    val summaryLabel: String
        get() = when {
            uris.isNotEmpty() -> "${uris.size} shared file${if (uris.size == 1) "" else "s"}"
            !text.isNullOrBlank() -> "Shared text / link"
            else -> "Shared item"
        }
}

sealed interface ShareTransferState {
    data object Idle : ShareTransferState
    data class WaitingForPair(val payload: PendingSharePayload) : ShareTransferState
    data class Sending(
        val label: String,
        val progress: UploadProgress? = null,
    ) : ShareTransferState
    data class Completed(
        val message: String,
        val autoCloseEligible: Boolean,
    ) : ShareTransferState
    data class Failed(
        val error: String,
        val payload: PendingSharePayload,
    ) : ShareTransferState
}

data class MainUiState(
    val currentTab: AppTab = AppTab.TRANSFER,
    val connectionState: ConnectionState = ConnectionState.UNPAIRED,
    val profiles: List<ServerProfile> = emptyList(),
    val activeProfileId: String? = null,
    val sharedToken: String? = null,
    val deviceName: String = "Redmi K50i",
    val onlineDevices: List<PresenceDevice> = emptyList(),
    val inboxDir: String = "",
    val items: List<FeedItem> = emptyList(),
    val selectedFilter: FeedFilter = FeedFilter.ALL,
    val isRefreshing: Boolean = false,
    val composerText: String = "",
    val isSendingText: Boolean = false,
    val uploadProgress: UploadProgress? = null,
    val downloadingItemId: String? = null,
    val downloadPercent: Int = 0,
    val isProbing: Boolean = false,
    val probeResults: Map<String, ProbeResult> = emptyMap(),
    val isPairing: Boolean = false,
    val pairStatusMessage: String? = null,
    val previewImageItem: FeedItem? = null,
    val shareTransferState: ShareTransferState = ShareTransferState.Idle,
) {
    val activeProfile: ServerProfile?
        get() = profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()

    val effectiveUrl: String
        get() = activeProfile?.url.orEmpty()

    val effectiveToken: String?
        get() = activeProfile?.token?.takeIf { it.isNotBlank() } ?: sharedToken

    val isPaired: Boolean
        get() = effectiveUrl.isNotBlank() && !effectiveToken.isNullOrBlank()

    val filteredItems: List<FeedItem>
        get() = ProtocolParser.filterItems(items, selectedFilter)
}

sealed interface UiOneShotEvent {
    data class ToastMessage(val text: String) : UiOneShotEvent
    data object FinishShareActivity : UiOneShotEvent
}

class MainViewModel(application: Application) : AndroidViewModel(application) {

    private val repo = ProfileRepository(application)
    val apiClient = K50iApiClient()
    private val prober = ProfileProber(
        ProfileHealthChecker { url, tok -> apiClient.probeHealthAndAuth(url, tok) }
    )

    private val _uiState = MutableStateFlow(MainUiState())
    val uiState: StateFlow<MainUiState> = _uiState.asStateFlow()

    private val _events = MutableSharedFlow<UiOneShotEvent>(extraBufferCapacity = 16)
    val events: SharedFlow<UiOneShotEvent> = _events.asSharedFlow()

    private var activeWebSocket: WebSocket? = null
    private var wsReconnectJob: Job? = null
    private var isForeground = false
    private var shareAutoCloseAllowed = false

    init {
        val initialProfiles = repo.loadProfiles()
        val activeId = repo.getActiveProfileId() ?: initialProfiles.firstOrNull()?.id
        val sharedToken = repo.getSharedToken()
        val deviceName = repo.loadDeviceName()
        val hasPairing = activeId != null &&
            initialProfiles.any { it.id == activeId && it.url.isNotBlank() } &&
            (!initialProfiles.firstOrNull { it.id == activeId }?.token.isNullOrBlank() || !sharedToken.isNullOrBlank())

        _uiState.value = MainUiState(
            currentTab = if (hasPairing) AppTab.TRANSFER else AppTab.NETWORKS,
            connectionState = if (hasPairing) ConnectionState.CONNECTING else ConnectionState.UNPAIRED,
            profiles = initialProfiles,
            activeProfileId = activeId,
            sharedToken = sharedToken,
            deviceName = deviceName,
        )
    }

    fun onForeground() {
        isForeground = true
        if (_uiState.value.isPaired) {
            refreshItemsAndConnectWs()
        }
    }

    fun onBackground() {
        isForeground = false
        wsReconnectJob?.cancel()
        wsReconnectJob = null
        closeWebSocket()
    }

    fun selectTab(tab: AppTab) {
        if (tab == AppTab.NETWORKS) {
            shareAutoCloseAllowed = false
        }
        _uiState.update { it.copy(currentTab = tab) }
    }

    fun selectFilter(filter: FeedFilter) {
        _uiState.update { it.copy(selectedFilter = filter) }
    }

    fun updateComposerText(text: String) {
        _uiState.update { it.copy(composerText = text) }
    }

    fun openImagePreview(item: FeedItem?) {
        _uiState.update { it.copy(previewImageItem = item) }
    }

    fun dismissShareOverlay(openFeed: Boolean = true) {
        shareAutoCloseAllowed = false
        _uiState.update {
            it.copy(
                shareTransferState = ShareTransferState.Idle,
                currentTab = if (openFeed && it.isPaired) AppTab.TRANSFER else it.currentTab,
            )
        }
    }

    fun refreshItems() {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (url.isBlank() || token.isNullOrBlank()) return

        viewModelScope.launch {
            _uiState.update { it.copy(isRefreshing = true) }
            try {
                val res = apiClient.fetchItems(url, token)
                _uiState.update {
                    it.copy(
                        items = res.items,
                        inboxDir = res.inboxDir,
                        onlineDevices = res.onlineDevices,
                        isRefreshing = false,
                    )
                }
            } catch (e: ApiException) {
                _uiState.update { it.copy(isRefreshing = false) }
                if (e.statusCode == 401) {
                    _uiState.update {
                        it.copy(
                            connectionState = ConnectionState.UNPAIRED,
                            pairStatusMessage = "Device token rejected (401). Please pair again.",
                        )
                    }
                }
                toast(e.message)
            } catch (e: Exception) {
                _uiState.update { it.copy(isRefreshing = false) }
                toast("Sync failed: ${e.message ?: "Network error"}")
            }
        }
    }

    fun sendComposerText() {
        val text = _uiState.value.composerText.trim()
        if (text.isEmpty()) return
        sendTextMessage(text, clearComposer = true)
    }

    fun pasteAndSend(clipboardText: String?) {
        val clean = clipboardText?.trim().orEmpty()
        if (clean.isEmpty()) {
            toast("Clipboard has no text to send")
            return
        }
        sendTextMessage(clean, clearComposer = false)
    }

    private fun sendTextMessage(text: String, clearComposer: Boolean) {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (url.isBlank() || token.isNullOrBlank()) {
            toast("Pair with your PC first")
            selectTab(AppTab.NETWORKS)
            return
        }

        viewModelScope.launch {
            _uiState.update { it.copy(isSendingText = true) }
            try {
                val created = apiClient.sendText(url, token, text)
                _uiState.update { cur ->
                    val merged = if (cur.items.any { it.id == created.id }) cur.items else listOf(created) + cur.items
                    cur.copy(
                        items = merged,
                        composerText = if (clearComposer) "" else cur.composerText,
                        isSendingText = false,
                    )
                }
                toast("Sent text to PC")
            } catch (e: Exception) {
                _uiState.update { it.copy(isSendingText = false) }
                toast("Failed to send text: ${e.message}")
            }
        }
    }

    fun sendToPcClipboard(text: String) {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (url.isBlank() || token.isNullOrBlank()) {
            toast("Pair with your PC first")
            return
        }
        viewModelScope.launch {
            try {
                apiClient.sendToPcClipboard(url, token, text)
                toast("Copied to Windows PC clipboard")
            } catch (e: Exception) {
                toast("PC clipboard failed: ${e.message}")
            }
        }
    }

    fun deleteFeedItem(id: String) {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (url.isBlank() || token.isNullOrBlank()) return

        viewModelScope.launch {
            try {
                apiClient.deleteItem(url, token, id)
                _uiState.update { cur ->
                    cur.copy(items = cur.items.filterNot { it.id == id })
                }
                toast("Removed item")
            } catch (e: Exception) {
                toast("Delete failed: ${e.message}")
            }
        }
    }

    fun uploadDocumentUris(uris: List<Uri>) {
        if (uris.isEmpty()) return
        val state = _uiState.value
        if (!state.isPaired) {
            toast("Pair with your PC first")
            selectTab(AppTab.NETWORKS)
            return
        }

        viewModelScope.launch {
            val sources = DocumentTreeHelper.resolveDocumentUris(getApplication(), uris)
            if (sources.isEmpty()) {
                toast("Could not read selected files")
                return@launch
            }
            performUpload(sources, fromShareSheet = false)
        }
    }

    fun uploadFolderTree(treeUri: Uri) {
        val state = _uiState.value
        if (!state.isPaired) {
            toast("Pair with your PC first")
            selectTab(AppTab.NETWORKS)
            return
        }

        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    uploadProgress = UploadProgress(
                        uploadId = "scan",
                        fileName = "Scanning folder…",
                        receivedBytes = 0L,
                        totalBytes = 0L,
                        isLocal = true,
                    )
                )
            }
            val sources = DocumentTreeHelper.resolveTreeUri(getApplication(), treeUri)
            if (sources.isEmpty()) {
                _uiState.update { it.copy(uploadProgress = null) }
                toast("Selected folder has no readable files")
                return@launch
            }
            performUpload(sources, fromShareSheet = false)
        }
    }

    fun downloadFeedItem(item: FeedItem) {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (url.isBlank() || token.isNullOrBlank()) return

        viewModelScope.launch {
            _uiState.update { it.copy(downloadingItemId = item.id, downloadPercent = 0) }
            try {
                val res: DownloadResult = apiClient.downloadToDownloads(
                    context = getApplication(),
                    baseUrl = url,
                    token = token,
                    item = item,
                ) { downloaded, total ->
                    val pct = if (total > 0L) ((downloaded * 100L) / total).toInt().coerceIn(0, 100) else 0
                    _uiState.update { it.copy(downloadPercent = pct) }
                }
                _uiState.update { it.copy(downloadingItemId = null, downloadPercent = 0) }
                TransferNotifications.showDownloadComplete(
                    context = getApplication(),
                    fileName = res.fileName,
                    displayPath = res.displayPath,
                    savedUri = res.savedUri,
                    mimeType = item.mimeType,
                )
                toast("Saved to ${res.displayPath}")
            } catch (e: Exception) {
                _uiState.update { it.copy(downloadingItemId = null, downloadPercent = 0) }
                toast("Download failed: ${e.message}")
            }
        }
    }

    // --- Profile & Pairing Actions ---

    fun addOrUpdateProfile(
        editingId: String?,
        name: String,
        rawUrl: String,
    ) {
        val cleanName = name.trim()
        val normalizedUrl = UrlUtils.normalizeUrl(rawUrl)
        if (cleanName.isEmpty() || normalizedUrl.isEmpty()) {
            toast("Enter a valid profile name and URL")
            return
        }

        val current = _uiState.value.profiles.toMutableList()
        val updatedProfile: ServerProfile
        if (editingId != null) {
            val idx = current.indexOfFirst { it.id == editingId }
            if (idx >= 0) {
                updatedProfile = current[idx].copy(name = cleanName, url = normalizedUrl)
                current[idx] = updatedProfile
            } else {
                updatedProfile = ServerProfile(
                    id = UUID.randomUUID().toString(),
                    name = cleanName,
                    url = normalizedUrl,
                    token = _uiState.value.sharedToken,
                    deviceName = _uiState.value.deviceName,
                )
                current.add(updatedProfile)
            }
        } else {
            updatedProfile = ServerProfile(
                id = UUID.randomUUID().toString(),
                name = cleanName,
                url = normalizedUrl,
                token = _uiState.value.sharedToken,
                deviceName = _uiState.value.deviceName,
            )
            current.add(updatedProfile)
        }

        repo.saveProfiles(current)
        val shouldActivate = _uiState.value.activeProfileId == null || _uiState.value.activeProfileId == editingId
        val nextActiveId = if (shouldActivate) updatedProfile.id else _uiState.value.activeProfileId
        repo.setActiveProfileId(nextActiveId)

        _uiState.update {
            it.copy(
                profiles = current,
                activeProfileId = nextActiveId,
            )
        }

        if (shouldActivate && _uiState.value.isPaired) {
            refreshItemsAndConnectWs()
        }
    }

    fun deleteProfile(id: String) {
        val current = _uiState.value.profiles.filterNot { it.id == id }
        repo.saveProfiles(current)
        val nextActiveId = if (_uiState.value.activeProfileId == id) {
            current.firstOrNull()?.id
        } else {
            _uiState.value.activeProfileId
        }
        repo.setActiveProfileId(nextActiveId)
        _uiState.update { cur ->
            val nextState = cur.copy(
                profiles = current,
                activeProfileId = nextActiveId,
                probeResults = cur.probeResults - id,
            )
            nextState.copy(
                connectionState = if (nextState.isPaired) ConnectionState.CONNECTING else ConnectionState.UNPAIRED,
            )
        }
        if (_uiState.value.isPaired) {
            refreshItemsAndConnectWs()
        } else {
            closeWebSocket()
        }
    }

    fun activateProfile(profileId: String) {
        val target = _uiState.value.profiles.firstOrNull { it.id == profileId } ?: return
        repo.setActiveProfileId(target.id)
        _uiState.update {
            it.copy(
                activeProfileId = target.id,
                connectionState = if (it.effectiveToken.isNullOrBlank()) ConnectionState.UNPAIRED else ConnectionState.CONNECTING,
            )
        }
        if (!_uiState.value.effectiveToken.isNullOrBlank()) {
            refreshItemsAndConnectWs()
            toast("Switched to ${target.name}")
        } else {
            toast("Selected ${target.name}. Pair with PIN or QR to connect.")
        }
    }

    fun autoProbeProfiles() {
        val state = _uiState.value
        if (state.profiles.isEmpty()) {
            toast("Add at least one PC profile first")
            return
        }
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    isProbing = true,
                    connectionState = ConnectionState.PROBING,
                    pairStatusMessage = "Probing ${state.profiles.size} network profile(s)…",
                )
            }
            val summary = prober.probeAll(state.profiles, state.sharedToken)
            val resultMap = summary.results.associateBy { it.profile.id }

            val best = summary.bestProfile
            if (best != null) {
                val updatedProfiles = state.profiles.map { p ->
                    if (p.id == best.id) p.copy(lastConnectedAt = System.currentTimeMillis()) else p
                }
                repo.saveProfiles(updatedProfiles)
                repo.setActiveProfileId(best.id)

                val bestResult = resultMap[best.id]
                val msg = buildString {
                    append("Connected via ${best.name}")
                    if (bestResult != null && bestResult.latencyMs > 0) {
                        append(" (${bestResult.latencyMs}ms)")
                    }
                }
                _uiState.update {
                    it.copy(
                        isProbing = false,
                        profiles = updatedProfiles,
                        activeProfileId = best.id,
                        probeResults = resultMap,
                        pairStatusMessage = msg,
                        connectionState = if (it.effectiveToken.isNullOrBlank()) ConnectionState.UNPAIRED else ConnectionState.CONNECTING,
                    )
                }
                toast(msg)
                if (!_uiState.value.effectiveToken.isNullOrBlank()) {
                    refreshItemsAndConnectWs()
                    retryPendingShareIfReady()
                }
            } else {
                _uiState.update {
                    it.copy(
                        isProbing = false,
                        probeResults = resultMap,
                        pairStatusMessage = "No PC profile responded. Check Wi-Fi, Hotspot, or Tailscale.",
                        connectionState = if (it.isPaired) ConnectionState.DISCONNECTED else ConnectionState.UNPAIRED,
                    )
                }
                toast("No saved PC profile reachable")
            }
        }
    }

    fun pairWithPin(
        rawUrl: String,
        pin: String,
        deviceName: String,
        preferredProfileName: String? = null,
    ) {
        val normalizedUrl = UrlUtils.normalizeUrl(rawUrl)
        val cleanPin = pin.trim()
        if (normalizedUrl.isEmpty()) {
            _uiState.update { it.copy(pairStatusMessage = "Enter a valid PC URL (e.g. http://192.168.1.10:3456)") }
            return
        }
        if (cleanPin.isEmpty()) {
            _uiState.update { it.copy(pairStatusMessage = "Enter the 6-digit pairing PIN from your PC") }
            return
        }

        viewModelScope.launch {
            _uiState.update { it.copy(isPairing = true, pairStatusMessage = "Pairing with $normalizedUrl…") }
            try {
                val resp = apiClient.pairWithPin(normalizedUrl, cleanPin, deviceName)
                onPairingSucceeded(normalizedUrl, resp.token!!, resp.device?.name ?: deviceName, preferredProfileName)
            } catch (e: Exception) {
                _uiState.update {
                    it.copy(
                        isPairing = false,
                        pairStatusMessage = "Pairing failed: ${e.message}",
                    )
                }
            }
        }
    }

    fun pairWithQrOrLink(rawLinkOrText: String, deviceName: String) {
        val parsed = UrlUtils.parsePairLink(rawLinkOrText)
        if (parsed == null) {
            val normalized = UrlUtils.normalizeUrl(rawLinkOrText)
            if (normalized.isNotEmpty()) {
                _uiState.update {
                    it.copy(pairStatusMessage = "Found PC URL $normalized — enter the 6-digit PIN to pair.")
                }
                addOrUpdateProfile(
                    editingId = null,
                    name = repo.inferProfileName(normalized),
                    rawUrl = normalized,
                )
            } else {
                _uiState.update {
                    it.copy(pairStatusMessage = "Invalid QR link. Expected http://ip:port/pair?t=...")
                }
            }
            return
        }

        viewModelScope.launch {
            _uiState.update { it.copy(isPairing = true, pairStatusMessage = "Pairing via QR link (${parsed.baseUrl})…") }
            try {
                val resp = apiClient.pairWithToken(parsed.baseUrl, parsed.pairToken, deviceName)
                onPairingSucceeded(parsed.baseUrl, resp.token!!, resp.device?.name ?: deviceName, null)
            } catch (e: Exception) {
                _uiState.update {
                    it.copy(
                        isPairing = false,
                        pairStatusMessage = "QR pairing failed: ${e.message}",
                    )
                }
            }
        }
    }

    fun unpairAll() {
        closeWebSocket()
        wsReconnectJob?.cancel()
        val cleared = repo.clearAuthTokens()
        _uiState.update {
            it.copy(
                profiles = cleared,
                sharedToken = null,
                connectionState = ConnectionState.UNPAIRED,
                onlineDevices = emptyList(),
                items = emptyList(),
                pairStatusMessage = "Unpaired this device. Pair with PIN or QR to reconnect.",
            )
        }
        toast("Unpaired device")
    }

    fun saveDeviceName(name: String) {
        val clean = name.trim().take(48)
        if (clean.isEmpty()) return
        repo.saveDeviceName(clean)
        _uiState.update { it.copy(deviceName = clean) }
    }

    // --- Share Sheet Handling ---

    fun handleSharePayload(uris: List<Uri>, sharedText: String?) {
        val cleanText = sharedText?.takeIf { it.isNotBlank() }
        if (uris.isEmpty() && cleanText == null) return

        val payload = PendingSharePayload(uris = uris, text = cleanText)
        shareAutoCloseAllowed = true

        val state = _uiState.value
        if (!state.isPaired) {
            _uiState.update {
                it.copy(
                    currentTab = AppTab.NETWORKS,
                    shareTransferState = ShareTransferState.WaitingForPair(payload),
                )
            }
            return
        }

        executeSharePayload(payload)
    }

    fun retrySharePayload(payload: PendingSharePayload) {
        shareAutoCloseAllowed = true
        executeSharePayload(payload)
    }

    private fun retryPendingShareIfReady() {
        val waiting = _uiState.value.shareTransferState as? ShareTransferState.WaitingForPair ?: return
        if (_uiState.value.isPaired) {
            executeSharePayload(waiting.payload)
        }
    }

    private fun executeSharePayload(payload: PendingSharePayload) {
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    shareTransferState = ShareTransferState.Sending("Preparing ${payload.summaryLabel}…")
                )
            }

            if (payload.uris.isNotEmpty()) {
                val sources = DocumentTreeHelper.resolveDocumentUris(getApplication(), payload.uris)
                if (sources.isEmpty()) {
                    val err = "Could not open shared file(s)"
                    _uiState.update { it.copy(shareTransferState = ShareTransferState.Failed(err, payload)) }
                    return@launch
                }
                performUploadWithAutoProbe(sources, payload)
            } else if (!payload.text.isNullOrBlank()) {
                sendSharedTextWithAutoProbe(payload.text, payload)
            }
        }
    }

    private suspend fun sendSharedTextWithAutoProbe(text: String, payload: PendingSharePayload) {
        val targetUrl = _uiState.value.effectiveUrl
        val token = _uiState.value.effectiveToken.orEmpty()
        try {
            val created = apiClient.sendText(targetUrl, token, text)
            onShareTextSucceeded(created)
        } catch (e: IOException) {
            // Try probing other saved profiles (e.g. user moved from Home Wi-Fi to Tailscale)
            val fallback = findReachableFallbackProfile(targetUrl, token)
            if (fallback != null) {
                val fallbackToken = fallback.token?.takeIf { it.isNotBlank() } ?: token
                try {
                    val created = apiClient.sendText(fallback.url, fallbackToken, text)
                    switchActiveProfileSilent(fallback)
                    onShareTextSucceeded(created)
                    return
                } catch (e2: Exception) {
                    failShare(payload, e2.message ?: "Send failed")
                    return
                }
            }
            failShare(payload, e.message ?: "PC unreachable")
        } catch (e: Exception) {
            failShare(payload, e.message ?: "Send failed")
        }
    }

    private suspend fun performUploadWithAutoProbe(
        sources: List<UploadSource>,
        payload: PendingSharePayload,
    ) {
        val state = _uiState.value
        val targetUrl = state.effectiveUrl
        val token = state.effectiveToken.orEmpty()

        try {
            performUploadInternal(targetUrl, token, sources, fromShareSheet = true)
        } catch (e: IOException) {
            if (e is ApiException) {
                failShare(payload, e.message)
                return
            }
            val fallback = findReachableFallbackProfile(targetUrl, token)
            if (fallback != null) {
                val fallbackToken = fallback.token?.takeIf { it.isNotBlank() } ?: token
                try {
                    switchActiveProfileSilent(fallback)
                    performUploadInternal(fallback.url, fallbackToken, sources, fromShareSheet = true)
                    return
                } catch (e2: Exception) {
                    failShare(payload, e2.message ?: "Upload failed")
                    return
                }
            }
            failShare(payload, e.message ?: "PC unreachable")
        } catch (e: Exception) {
            failShare(payload, e.message ?: "Upload failed")
        }
    }

    private suspend fun performUpload(sources: List<UploadSource>, fromShareSheet: Boolean) {
        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken ?: return
        try {
            performUploadInternal(url, token, sources, fromShareSheet)
        } catch (e: Exception) {
            _uiState.update { it.copy(uploadProgress = null) }
            TransferNotifications.showTransferError(
                getApplication(),
                "Upload failed",
                e.message ?: "Network error",
            )
            toast("Upload failed: ${e.message}")
        }
    }

    private suspend fun performUploadInternal(
        url: String,
        token: String,
        sources: List<UploadSource>,
        fromShareSheet: Boolean,
    ) {
        val label = if (sources.size == 1) {
            "Sending ${sources.first().relativeName}…"
        } else {
            "Sending ${sources.size} files…"
        }

        _uiState.update {
            val initProgress = UploadProgress(
                uploadId = "local",
                fileName = sources.first().relativeName,
                receivedBytes = 0L,
                totalBytes = sources.sumOf { s -> s.sizeBytes.coerceAtLeast(0L) },
                isLocal = true,
            )
            it.copy(
                uploadProgress = initProgress,
                shareTransferState = if (fromShareSheet) {
                    ShareTransferState.Sending(label, initProgress)
                } else {
                    it.shareTransferState
                },
            )
        }

        TransferNotifications.showUploadProgress(
            context = getApplication(),
            title = "K50i Drop",
            subtitle = label,
            percent = 0,
            indeterminate = true,
        )

        val uploaded = apiClient.uploadFiles(
            context = getApplication(),
            baseUrl = url,
            token = token,
            sources = sources,
        ) { progress ->
            _uiState.update { cur ->
                cur.copy(
                    uploadProgress = progress,
                    shareTransferState = if (fromShareSheet && cur.shareTransferState is ShareTransferState.Sending) {
                        ShareTransferState.Sending(label, progress)
                    } else {
                        cur.shareTransferState
                    },
                )
            }
            TransferNotifications.showUploadProgress(
                context = getApplication(),
                title = "Sending to PC (${progress.percent}%)",
                subtitle = progress.fileName,
                percent = progress.percent,
                indeterminate = progress.totalBytes <= 0L,
            )
        }

        val successMsg = "Sent ${uploaded.size} file${if (uploaded.size == 1) "" else "s"} to PC"
        _uiState.update { cur ->
            val existingIds = cur.items.mapTo(HashSet()) { it.id }
            val additions = uploaded.filterNot { it.id in existingIds }.reversed()
            cur.copy(
                uploadProgress = null,
                items = additions + cur.items,
                shareTransferState = if (fromShareSheet) {
                    ShareTransferState.Completed(successMsg, autoCloseEligible = shareAutoCloseAllowed)
                } else {
                    cur.shareTransferState
                },
            )
        }

        TransferNotifications.showUploadComplete(
            context = getApplication(),
            title = "K50i Drop",
            subtitle = successMsg,
        )
        toast(successMsg)

        if (fromShareSheet && shareAutoCloseAllowed) {
            delay(750L)
            if (shareAutoCloseAllowed && _uiState.value.shareTransferState is ShareTransferState.Completed) {
                _events.tryEmit(UiOneShotEvent.FinishShareActivity)
            }
        }
    }

    private suspend fun onShareTextSucceeded(created: FeedItem) {
        val msg = if (created.isUrl) "Sent link to PC!" else "Sent text to PC!"
        _uiState.update { cur ->
            val merged = if (cur.items.any { it.id == created.id }) cur.items else listOf(created) + cur.items
            cur.copy(
                items = merged,
                shareTransferState = ShareTransferState.Completed(msg, autoCloseEligible = shareAutoCloseAllowed),
            )
        }
        TransferNotifications.showUploadComplete(getApplication(), "K50i Drop", msg)
        toast(msg)
        if (shareAutoCloseAllowed) {
            delay(650L)
            if (shareAutoCloseAllowed && _uiState.value.shareTransferState is ShareTransferState.Completed) {
                _events.tryEmit(UiOneShotEvent.FinishShareActivity)
            }
        }
    }

    private fun failShare(payload: PendingSharePayload, error: String) {
        TransferNotifications.showTransferError(getApplication(), "Share failed", error)
        _uiState.update {
            it.copy(
                uploadProgress = null,
                shareTransferState = ShareTransferState.Failed(error, payload),
            )
        }
    }

    private suspend fun findReachableFallbackProfile(
        excludeUrl: String,
        token: String,
    ): ServerProfile? {
        val others = _uiState.value.profiles.filter { UrlUtils.normalizeUrl(it.url) != excludeUrl }
        if (others.isEmpty()) return null
        return prober.probeAll(others, token).bestProfile
    }

    private fun switchActiveProfileSilent(profile: ServerProfile) {
        repo.setActiveProfileId(profile.id)
        _uiState.update { it.copy(activeProfileId = profile.id) }
    }

    private fun onPairingSucceeded(
        normalizedUrl: String,
        token: String,
        deviceName: String,
        preferredName: String?,
    ) {
        val (profiles, savedProfile) = repo.upsertPairedProfile(
            baseUrl = normalizedUrl,
            token = token,
            deviceName = deviceName,
            preferredName = preferredName,
        )
        _uiState.update {
            it.copy(
                isPairing = false,
                profiles = profiles,
                activeProfileId = savedProfile.id,
                sharedToken = token,
                deviceName = deviceName,
                pairStatusMessage = "Paired with ${savedProfile.name} ($normalizedUrl)",
                currentTab = AppTab.TRANSFER,
                connectionState = ConnectionState.CONNECTING,
            )
        }
        toast("Paired with PC!")
        refreshItemsAndConnectWs()
        retryPendingShareIfReady()
    }

    // --- Real-time WebSocket Management ---

    private fun refreshItemsAndConnectWs() {
        refreshItems()
        connectWebSocket()
    }

    private fun connectWebSocket() {
        wsReconnectJob?.cancel()
        wsReconnectJob = null
        closeWebSocket()

        val state = _uiState.value
        val url = state.effectiveUrl
        val token = state.effectiveToken
        if (!isForeground || url.isBlank() || token.isNullOrBlank()) return

        _uiState.update { it.copy(connectionState = ConnectionState.CONNECTING) }

        activeWebSocket = apiClient.connectWebSocket(
            baseUrl = url,
            token = token,
            callbacks = object : WsCallbacks {
                override fun onConnected() {
                    _uiState.update { it.copy(connectionState = ConnectionState.CONNECTED) }
                }

                override fun onEvent(event: WsEvent) {
                    handleWsEvent(event)
                }

                override fun onDisconnected(reason: String) {
                    activeWebSocket = null
                    _uiState.update {
                        if (it.isPaired) it.copy(connectionState = ConnectionState.DISCONNECTED)
                        else it.copy(connectionState = ConnectionState.UNPAIRED)
                    }
                    scheduleWsReconnect()
                }
            },
        )
    }

    private fun handleWsEvent(event: WsEvent) {
        when (event) {
            is WsEvent.Presence -> {
                _uiState.update { it.copy(onlineDevices = event.devices) }
            }
            is WsEvent.ItemAdded -> {
                _uiState.update { cur ->
                    if (cur.items.any { it.id == event.item.id }) cur
                    else cur.copy(items = listOf(event.item) + cur.items)
                }
            }
            is WsEvent.ItemDeleted -> {
                _uiState.update { cur ->
                    cur.copy(items = cur.items.filterNot { it.id == event.id })
                }
            }
            is WsEvent.UploadProgressEvent -> {
                _uiState.update { cur ->
                    // Do not overwrite our local upload indicator if we are currently uploading
                    if (cur.uploadProgress?.isLocal == true) cur
                    else cur.copy(uploadProgress = event.progress)
                }
            }
            is WsEvent.UploadDone -> {
                _uiState.update { cur ->
                    if (cur.uploadProgress?.isLocal == true) cur
                    else cur.copy(uploadProgress = null)
                }
            }
        }
    }

    private fun scheduleWsReconnect() {
        if (!isForeground || !_uiState.value.isPaired) return
        if (wsReconnectJob?.isActive == true) return

        wsReconnectJob = viewModelScope.launch {
            delay(2500L)
            if (isActive && isForeground && _uiState.value.isPaired && activeWebSocket == null) {
                connectWebSocket()
            }
        }
    }

    private fun closeWebSocket() {
        try {
            activeWebSocket?.close(1000, "Client closing")
        } catch (_: Exception) {
        }
        activeWebSocket = null
    }

    private fun toast(message: String) {
        _events.tryEmit(UiOneShotEvent.ToastMessage(message))
    }

    override fun onCleared() {
        super.onCleared()
        closeWebSocket()
    }
}
