package com.k50idrop.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import coil.Coil
import coil.ImageLoader
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.k50idrop.app.data.DocumentTreeHelper
import com.k50idrop.app.model.ConnectionState
import com.k50idrop.app.ui.AppTab
import com.k50idrop.app.ui.K50iColors
import com.k50idrop.app.ui.K50iDropTheme
import com.k50idrop.app.ui.MainViewModel
import com.k50idrop.app.ui.PairNetworksScreen
import com.k50idrop.app.ui.ShareProgressCard
import com.k50idrop.app.ui.TransferFeedScreen
import com.k50idrop.app.ui.TransferNotifications
import com.k50idrop.app.ui.UiOneShotEvent
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {

    private val viewModel: MainViewModel by viewModels()

    private val openMultipleDocsLauncher = registerForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments()
    ) { uris ->
        if (uris.isNotEmpty()) {
            viewModel.uploadDocumentUris(uris)
        }
    }

    private val openFolderTreeLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { treeUri ->
        if (treeUri != null) {
            viewModel.uploadFolderTree(treeUri)
        }
    }

    private val qrScannerLauncher = registerForActivityResult(ScanContract()) { result ->
        val scanned = result.contents?.trim().orEmpty()
        if (scanned.isNotEmpty()) {
            viewModel.pairWithQrOrLink(scanned, viewModel.uiState.value.deviceName)
        }
    }

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { _ -> }

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        TransferNotifications.ensureChannel(this)
        requestNotificationPermissionIfNeeded()

        Coil.setImageLoader(
            ImageLoader.Builder(this)
                .okHttpClient(viewModel.apiClient.sharedHttpClient)
                .crossfade(true)
                .build()
        )

        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                viewModel.events.collect { event ->
                    when (event) {
                        is UiOneShotEvent.ToastMessage -> {
                            Toast.makeText(this@MainActivity, event.text, Toast.LENGTH_SHORT).show()
                        }
                        UiOneShotEvent.FinishShareActivity -> {
                            finish()
                        }
                    }
                }
            }
        }

        handleIncomingIntent(intent)

        setContent {
            K50iDropTheme {
                val state by viewModel.uiState.collectAsState()

                val statusDotColor = when (state.connectionState) {
                    ConnectionState.CONNECTED -> K50iColors.DotOnline
                    ConnectionState.CONNECTING, ConnectionState.PROBING -> K50iColors.DotConnecting
                    ConnectionState.DISCONNECTED, ConnectionState.UNPAIRED -> K50iColors.DotOffline
                }

                Scaffold(
                    containerColor = K50iColors.BgDark,
                    topBar = {
                        Column {
                            TopAppBar(
                                colors = TopAppBarDefaults.topAppBarColors(
                                    containerColor = K50iColors.BgDark,
                                    titleContentColor = K50iColors.TextPrimary,
                                ),
                                title = {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    ) {
                                        Image(
                                            painter = painterResource(R.drawable.ic_launcher_foreground),
                                            contentDescription = null,
                                            modifier = Modifier.size(34.dp),
                                        )
                                        Column {
                                            Text(
                                                text = "K50i Drop",
                                                style = MaterialTheme.typography.titleMedium,
                                                fontWeight = FontWeight.Bold,
                                            )
                                            Row(verticalAlignment = Alignment.CenterVertically) {
                                                Box(
                                                    modifier = Modifier
                                                        .size(7.dp)
                                                        .clip(CircleShape)
                                                        .background(statusDotColor),
                                                )
                                                Spacer(modifier = Modifier.width(5.dp))
                                                Text(
                                                    text = state.connectionState.label,
                                                    fontSize = 11.sp,
                                                    color = K50iColors.TextMuted,
                                                )
                                            }
                                        }
                                    }
                                },
                                actions = {
                                    Surface(
                                        shape = CircleShape,
                                        color = K50iColors.SurfaceElevated,
                                        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                                        modifier = Modifier.padding(end = 12.dp),
                                    ) {
                                        Text(
                                            text = state.activeProfile?.name ?: "Unpaired",
                                            fontSize = 11.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            color = if (state.isPaired) K50iColors.TextPrimary else K50iColors.TextMuted,
                                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                                        )
                                    }
                                },
                            )
                            HorizontalDivider(thickness = 1.dp, color = K50iColors.BorderSubtle)
                        }
                    },
                    bottomBar = {
                        Column {
                            HorizontalDivider(thickness = 1.dp, color = K50iColors.BorderSubtle)
                            NavigationBar(
                                containerColor = K50iColors.SurfaceDark,
                                contentColor = K50iColors.TextPrimary,
                            ) {
                                NavigationBarItem(
                                    selected = state.currentTab == AppTab.TRANSFER,
                                    onClick = { viewModel.selectTab(AppTab.TRANSFER) },
                                    icon = {
                                        Icon(
                                            imageVector = Icons.AutoMirrored.Filled.Send,
                                            contentDescription = AppTab.TRANSFER.label,
                                        )
                                    },
                                    label = { Text(AppTab.TRANSFER.label, fontSize = 11.sp) },
                                    colors = NavigationBarItemDefaults.colors(
                                        selectedIconColor = K50iColors.PrimaryWhite,
                                        selectedTextColor = K50iColors.PrimaryWhite,
                                        indicatorColor = K50iColors.SurfaceElevated,
                                        unselectedIconColor = K50iColors.TextMuted,
                                        unselectedTextColor = K50iColors.TextMuted,
                                    ),
                                )
                                NavigationBarItem(
                                    selected = state.currentTab == AppTab.NETWORKS,
                                    onClick = { viewModel.selectTab(AppTab.NETWORKS) },
                                    icon = {
                                        Icon(
                                            imageVector = Icons.Default.Settings,
                                            contentDescription = AppTab.NETWORKS.label,
                                        )
                                    },
                                    label = { Text(AppTab.NETWORKS.label, fontSize = 11.sp) },
                                    colors = NavigationBarItemDefaults.colors(
                                        selectedIconColor = K50iColors.PrimaryWhite,
                                        selectedTextColor = K50iColors.PrimaryWhite,
                                        indicatorColor = K50iColors.SurfaceElevated,
                                        unselectedIconColor = K50iColors.TextMuted,
                                        unselectedTextColor = K50iColors.TextMuted,
                                    ),
                                )
                            }
                        }
                    },
                ) { innerPadding ->
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(innerPadding)
                            .background(K50iColors.BgDark),
                    ) {
                        ShareProgressCard(
                            shareState = state.shareTransferState,
                            onRetry = { payload -> viewModel.retrySharePayload(payload) },
                            onOpenPair = {
                                viewModel.selectTab(AppTab.NETWORKS)
                            },
                            onDismiss = { viewModel.dismissShareOverlay(openFeed = true) },
                        )

                        when (state.currentTab) {
                            AppTab.TRANSFER -> {
                                TransferFeedScreen(
                                    state = state,
                                    onPickFiles = {
                                        openMultipleDocsLauncher.launch(arrayOf("*/*"))
                                    },
                                    onPickFolder = {
                                        openFolderTreeLauncher.launch(null)
                                    },
                                    onComposerChange = viewModel::updateComposerText,
                                    onSendText = viewModel::sendComposerText,
                                    onPasteAndSend = viewModel::pasteAndSend,
                                    onFilterChange = viewModel::selectFilter,
                                    onRefresh = viewModel::refreshItems,
                                    onAutoProbe = viewModel::autoProbeProfiles,
                                    onDownloadItem = viewModel::downloadFeedItem,
                                    onDeleteItem = viewModel::deleteFeedItem,
                                    onSendToPcClipboard = viewModel::sendToPcClipboard,
                                    onOpenPairTab = { viewModel.selectTab(AppTab.NETWORKS) },
                                    onPreviewImage = viewModel::openImagePreview,
                                )
                            }

                            AppTab.NETWORKS -> {
                                PairNetworksScreen(
                                    state = state,
                                    onScanQr = { launchQrScanner() },
                                    onPairWithQrLink = viewModel::pairWithQrOrLink,
                                    onPairWithPin = { url, pin, deviceName ->
                                        viewModel.pairWithPin(url, pin, deviceName)
                                    },
                                    onAutoProbe = viewModel::autoProbeProfiles,
                                    onActivateProfile = viewModel::activateProfile,
                                    onAddOrUpdateProfile = viewModel::addOrUpdateProfile,
                                    onDeleteProfile = viewModel::deleteProfile,
                                    onUnpairAll = viewModel::unpairAll,
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        viewModel.onForeground()
    }

    override fun onStop() {
        super.onStop()
        viewModel.onBackground()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun launchQrScanner() {
        val options = ScanOptions()
            .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            .setPrompt("Point at the K50i Drop QR code on your PC")
            .setCameraId(0)
            .setBeepEnabled(false)
            .setBarcodeImageEnabled(false)
            .setOrientationLocked(false)
        qrScannerLauncher.launch(options)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent == null) return
        val action = intent.action ?: return

        if (action == Intent.ACTION_SEND || action == Intent.ACTION_SEND_MULTIPLE) {
            val uris = DocumentTreeHelper.extractSharedUris(intent)
            val sharedText = intent.getStringExtra(Intent.EXTRA_TEXT)
            if (uris.isNotEmpty() || !sharedText.isNullOrBlank()) {
                viewModel.handleSharePayload(uris, sharedText)
            }
        } else if (action == Intent.ACTION_VIEW) {
            val data = intent.dataString ?: return
            if (data.contains("pair", ignoreCase = true) && data.contains("t=")) {
                viewModel.pairWithQrOrLink(data, viewModel.uiState.value.deviceName)
            }
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}
