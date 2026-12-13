package com.k50idrop.app.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import coil.compose.AsyncImage
import coil.request.ImageRequest
import com.k50idrop.app.R
import com.k50idrop.app.model.ConnectionState
import com.k50idrop.app.model.FeedFilter
import com.k50idrop.app.model.FeedItem
import com.k50idrop.app.network.ProtocolParser
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

@Composable
fun TransferFeedScreen(
    state: MainUiState,
    onPickFiles: () -> Unit,
    onPickFolder: () -> Unit,
    onComposerChange: (String) -> Unit,
    onSendText: () -> Unit,
    onPasteAndSend: (String?) -> Unit,
    onFilterChange: (FeedFilter) -> Unit,
    onRefresh: () -> Unit,
    onAutoProbe: () -> Unit,
    onDownloadItem: (FeedItem) -> Unit,
    onDeleteItem: (String) -> Unit,
    onSendToPcClipboard: (String) -> Unit,
    onOpenPairTab: () -> Unit,
    onPreviewImage: (FeedItem?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item(key = "status_banner") {
            ConnectionPresenceCard(
                state = state,
                onAutoProbe = onAutoProbe,
                onOpenPairTab = onOpenPairTab,
            )
        }

        item(key = "composer_card") {
            ComposerCard(
                state = state,
                onPickFiles = onPickFiles,
                onPickFolder = onPickFolder,
                onComposerChange = onComposerChange,
                onSendText = onSendText,
                onPasteAndSend = {
                    val clip = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                    val text = clip?.primaryClip?.takeIf { it.itemCount > 0 }
                        ?.getItemAt(0)?.coerceToText(context)?.toString()
                    onPasteAndSend(text)
                },
            )
        }

        item(key = "feed_header") {
            FeedHeaderRow(
                totalFiltered = state.filteredItems.size,
                selectedFilter = state.selectedFilter,
                isRefreshing = state.isRefreshing,
                onFilterChange = onFilterChange,
                onRefresh = onRefresh,
            )
        }

        if (!state.isPaired) {
            item(key = "unpaired_empty") {
                EmptyStateCard(
                    title = "Not paired with a Windows PC yet",
                    subtitle = "Pair once with a 6-digit PIN or QR scan in Pair & Networks, then send files, folders, and links instantly.",
                    ctaLabel = "Open Pair & Networks",
                    onCtaClick = onOpenPairTab,
                )
            }
        } else if (state.filteredItems.isEmpty()) {
            item(key = "empty_feed") {
                EmptyStateCard(
                    title = if (state.items.isEmpty()) "Shared Feed is empty" else "No matching items",
                    subtitle = if (state.items.isEmpty()) {
                        "Send files, photos, folders, or quick text above—or drop anything onto your Windows PC Edge Bar / Notch."
                    } else {
                        "Switch filter chips above to view other shared items."
                    },
                    ctaLabel = null,
                    onCtaClick = null,
                )
            }
        } else {
            items(
                items = state.filteredItems,
                key = { it.id },
            ) { item ->
                FeedItemCard(
                    item = item,
                    baseUrl = state.effectiveUrl,
                    token = state.effectiveToken.orEmpty(),
                    isDownloading = state.downloadingItemId == item.id,
                    downloadPercent = state.downloadPercent,
                    onCopyText = { text ->
                        copyToAndroidClipboard(context, text)
                        Toast.makeText(context, "Copied to clipboard", Toast.LENGTH_SHORT).show()
                    },
                    onSendToPcClipboard = { text -> onSendToPcClipboard(text) },
                    onOpenLink = { url ->
                        try {
                            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                        } catch (_: Exception) {
                            Toast.makeText(context, "Cannot open link", Toast.LENGTH_SHORT).show()
                        }
                    },
                    onDownload = { onDownloadItem(item) },
                    onDelete = { onDeleteItem(item.id) },
                    onPreviewImage = { onPreviewImage(item) },
                )
            }
        }

        item(key = "bottom_spacer") {
            Spacer(modifier = Modifier.height(12.dp))
        }
    }

    state.previewImageItem?.let { previewItem ->
        FullScreenImagePreviewDialog(
            item = previewItem,
            baseUrl = state.effectiveUrl,
            token = state.effectiveToken.orEmpty(),
            onDismiss = { onPreviewImage(null) },
            onDownload = { onDownloadItem(previewItem) },
        )
    }
}

@Composable
private fun ConnectionPresenceCard(
    state: MainUiState,
    onAutoProbe: () -> Unit,
    onOpenPairTab: () -> Unit,
) {
    val dotColor = when (state.connectionState) {
        ConnectionState.CONNECTED -> K50iColors.DotOnline
        ConnectionState.CONNECTING, ConnectionState.PROBING -> K50iColors.DotConnecting
        ConnectionState.DISCONNECTED, ConnectionState.UNPAIRED -> K50iColors.DotOffline
    }

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .weight(1f)
                        .clickable { onOpenPairTab() },
                ) {
                    Box(
                        modifier = Modifier
                            .size(9.dp)
                            .clip(CircleShape)
                            .background(dotColor),
                    )
                    Spacer(modifier = Modifier.width(10.dp))
                    Column {
                        Text(
                            text = state.activeProfile?.name ?: "No PC selected",
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = buildString {
                                append(state.connectionState.label)
                                if (state.effectiveUrl.isNotBlank()) {
                                    append(" • ")
                                    append(state.effectiveUrl.removePrefix("http://"))
                                }
                            },
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                OutlinedButton(
                    onClick = onAutoProbe,
                    enabled = !state.isProbing && state.profiles.isNotEmpty(),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                    shape = RoundedCornerShape(10.dp),
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = K50iColors.SurfaceElevated,
                        contentColor = K50iColors.TextPrimary,
                    ),
                ) {
                    if (state.isProbing) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(14.dp),
                            strokeWidth = 2.dp,
                            color = K50iColors.PrimaryWhite,
                        )
                    } else {
                        Icon(
                            painter = painterResource(R.drawable.ic_wifi_probe),
                            contentDescription = "Auto-Probe",
                            modifier = Modifier.size(16.dp),
                            tint = K50iColors.PrimaryWhite,
                        )
                    }
                    Spacer(modifier = Modifier.width(6.dp))
                    Text("Probe", fontSize = 12.sp, color = K50iColors.TextPrimary)
                }
            }

            if (state.onlineDevices.isNotEmpty()) {
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(state.onlineDevices, key = { "${it.id}_${it.label}" }) { device ->
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = K50iColors.SurfaceElevated,
                            border = BorderStroke(1.dp, K50iColors.BorderStrong),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(6.dp)
                                        .clip(CircleShape)
                                        .background(K50iColors.DotOnline),
                                )
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    text = device.label,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Medium,
                                    color = K50iColors.TextSecondary,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ComposerCard(
    state: MainUiState,
    onPickFiles: () -> Unit,
    onPickFolder: () -> Unit,
    onComposerChange: (String) -> Unit,
    onSendText: () -> Unit,
    onPasteAndSend: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Button(
                    onClick = onPickFiles,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = K50iColors.PrimaryWhite,
                        contentColor = K50iColors.OnPrimaryBlack,
                    ),
                    shape = RoundedCornerShape(12.dp),
                    contentPadding = PaddingValues(vertical = 12.dp, horizontal = 10.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_upload_file),
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = "Send Files",
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                    )
                }

                OutlinedButton(
                    onClick = onPickFolder,
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = K50iColors.SurfaceElevated,
                        contentColor = K50iColors.TextPrimary,
                    ),
                    contentPadding = PaddingValues(vertical = 12.dp, horizontal = 10.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_folder),
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = "Send Folder",
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                    )
                }
            }

            AnimatedVisibility(visible = state.uploadProgress != null) {
                val prog = state.uploadProgress
                if (prog != null) {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = K50iColors.SurfaceInput,
                        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = if (prog.isLocal) "Sending ${prog.fileName}" else "Receiving ${prog.fileName}",
                                    style = MaterialTheme.typography.labelMedium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = if (prog.totalBytes > 0L) {
                                        "${prog.percent}% (${ProtocolParser.formatBytes(prog.receivedBytes)})"
                                    } else {
                                        ProtocolParser.formatBytes(prog.receivedBytes)
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = K50iColors.TextPrimary,
                                )
                            }
                            if (prog.totalBytes > 0L) {
                                LinearProgressIndicator(
                                    progress = { prog.fraction },
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(6.dp)
                                        .clip(RoundedCornerShape(999.dp)),
                                    color = K50iColors.PrimaryWhite,
                                    trackColor = K50iColors.BorderSubtle,
                                )
                            } else {
                                LinearProgressIndicator(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(6.dp)
                                        .clip(RoundedCornerShape(999.dp)),
                                    color = K50iColors.PrimaryWhite,
                                    trackColor = K50iColors.BorderSubtle,
                                )
                            }
                        }
                    }
                }
            }

            OutlinedTextField(
                value = state.composerText,
                onValueChange = onComposerChange,
                placeholder = {
                    Text(
                        "Quick text, OTP, or link to send to PC…",
                        color = K50iColors.TextMuted,
                        fontSize = 13.sp,
                    )
                },
                minLines = 2,
                maxLines = 4,
                shape = RoundedCornerShape(12.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedContainerColor = K50iColors.SurfaceInput,
                    unfocusedContainerColor = K50iColors.SurfaceInput,
                    focusedBorderColor = K50iColors.PrimaryWhite,
                    unfocusedBorderColor = K50iColors.BorderSubtle,
                    focusedTextColor = K50iColors.TextPrimary,
                    unfocusedTextColor = K50iColors.TextPrimary,
                    cursorColor = K50iColors.PrimaryWhite,
                ),
                modifier = Modifier.fillMaxWidth(),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = onPasteAndSend,
                    enabled = !state.isSendingText,
                    shape = RoundedCornerShape(11.dp),
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = K50iColors.SurfaceElevated,
                        contentColor = K50iColors.TextPrimary,
                    ),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_paste),
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                        tint = K50iColors.TextSecondary,
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text("Paste & Send", color = K50iColors.TextPrimary, fontSize = 13.sp)
                }

                Button(
                    onClick = onSendText,
                    enabled = state.composerText.isNotBlank() && !state.isSendingText,
                    shape = RoundedCornerShape(11.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = K50iColors.PrimaryWhite,
                        contentColor = K50iColors.OnPrimaryBlack,
                        disabledContainerColor = K50iColors.SurfaceElevated,
                        disabledContentColor = K50iColors.TextMuted,
                    ),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Filled.Send,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text("Send Text", fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FeedHeaderRow(
    totalFiltered: Int,
    selectedFilter: FeedFilter,
    isRefreshing: Boolean,
    onFilterChange: (FeedFilter) -> Unit,
    onRefresh: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = "Shared Feed",
                    style = MaterialTheme.typography.titleMedium,
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = "$totalFiltered item${if (totalFiltered == 1) "" else "s"}",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            IconButton(
                onClick = onRefresh,
                enabled = !isRefreshing,
                modifier = Modifier.size(34.dp),
            ) {
                if (isRefreshing) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(16.dp),
                        strokeWidth = 2.dp,
                        color = K50iColors.PrimaryWhite,
                    )
                } else {
                    Icon(
                        imageVector = Icons.Default.Refresh,
                        contentDescription = "Refresh feed",
                        tint = K50iColors.TextSecondary,
                    )
                }
            }
        }

        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(FeedFilter.entries) { filter ->
                val selected = filter == selectedFilter
                FilterChip(
                    selected = selected,
                    onClick = { onFilterChange(filter) },
                    label = {
                        Text(
                            text = filter.label,
                            fontSize = 12.sp,
                            fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                        )
                    },
                    colors = FilterChipDefaults.filterChipColors(
                        containerColor = K50iColors.SurfaceDark,
                        labelColor = K50iColors.TextMuted,
                        selectedContainerColor = K50iColors.PrimaryWhite,
                        selectedLabelColor = K50iColors.OnPrimaryBlack,
                    ),
                    border = FilterChipDefaults.filterChipBorder(
                        enabled = true,
                        selected = selected,
                        borderColor = K50iColors.BorderSubtle,
                        selectedBorderColor = K50iColors.PrimaryWhite,
                    ),
                )
            }
        }
    }
}

@Composable
private fun FeedItemCard(
    item: FeedItem,
    baseUrl: String,
    token: String,
    isDownloading: Boolean,
    downloadPercent: Int,
    onCopyText: (String) -> Unit,
    onSendToPcClipboard: (String) -> Unit,
    onOpenLink: (String) -> Unit,
    onDownload: () -> Unit,
    onDelete: () -> Unit,
    onPreviewImage: () -> Unit,
) {
    val context = LocalContext.current

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "${item.sender} • ${formatIsoTimestamp(item.createdAt)}",
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Surface(
                    shape = RoundedCornerShape(6.dp),
                    color = K50iColors.SurfaceElevated,
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                ) {
                    Text(
                        text = item.badgeLabel,
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Bold,
                        color = K50iColors.TextSecondary,
                        modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                    )
                }
            }

            if (item.isText) {
                val textBody = item.text.orEmpty()
                SelectionContainer {
                    Text(
                        text = textBody,
                        style = MaterialTheme.typography.bodyMedium,
                        color = K50iColors.TextPrimary,
                        textDecoration = if (item.isUrl) TextDecoration.Underline else TextDecoration.None,
                    )
                }

                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    item {
                        CompactActionButton(
                            label = "Copy",
                            iconRes = R.drawable.ic_copy,
                            primary = false,
                            onClick = { onCopyText(textBody) },
                        )
                    }
                    item {
                        CompactActionButton(
                            label = "PC Clip",
                            iconRes = R.drawable.ic_pc_clip,
                            primary = false,
                            onClick = { onSendToPcClipboard(textBody) },
                        )
                    }
                    if (item.isUrl) {
                        item {
                            CompactActionButton(
                                label = "Open Link",
                                iconRes = R.drawable.ic_open_in_new,
                                primary = true,
                                onClick = { onOpenLink(textBody) },
                            )
                        }
                    }
                    item {
                        IconButton(
                            onClick = onDelete,
                            modifier = Modifier.size(34.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Default.Delete,
                                contentDescription = "Remove item",
                                tint = K50iColors.TextMuted,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            } else if (item.isFile) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = item.displayName,
                        style = MaterialTheme.typography.titleMedium,
                        fontSize = 14.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = ProtocolParser.formatBytes(item.size),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }

                if (item.isImage && baseUrl.isNotBlank() && token.isNotBlank()) {
                    val imageUrl = "$baseUrl/api/files/${Uri.encode(item.id)}"
                    AsyncImage(
                        model = ImageRequest.Builder(context)
                            .data(imageUrl)
                            .addHeader("x-device-token", token)
                            .crossfade(true)
                            .build(),
                        contentDescription = item.downloadFileName,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 120.dp, max = 230.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(Color.Black)
                            .border(1.dp, K50iColors.BorderSubtle, RoundedCornerShape(12.dp))
                            .clickable { onPreviewImage() },
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Button(
                        onClick = onDownload,
                        enabled = !isDownloading,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = K50iColors.SurfaceElevated,
                            contentColor = K50iColors.TextPrimary,
                        ),
                        border = BorderStroke(1.dp, K50iColors.BorderStrong),
                        shape = RoundedCornerShape(10.dp),
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                    ) {
                        if (isDownloading) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(14.dp),
                                strokeWidth = 2.dp,
                                color = K50iColors.PrimaryWhite,
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                            Text(
                                text = if (downloadPercent > 0) "Saving $downloadPercent%" else "Saving…",
                                fontSize = 12.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        } else {
                            Icon(
                                painter = painterResource(R.drawable.ic_download),
                                contentDescription = null,
                                modifier = Modifier.size(15.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                            Text("Save to Downloads", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }

                    TextButton(
                        onClick = onDelete,
                        colors = ButtonDefaults.textButtonColors(contentColor = K50iColors.TextMuted),
                    ) {
                        Icon(
                            imageVector = Icons.Default.Delete,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.width(4.dp))
                        Text("Remove", fontSize = 12.sp)
                    }
                }
            }
        }
    }
}

@Composable
private fun CompactActionButton(
    label: String,
    iconRes: Int,
    primary: Boolean,
    onClick: () -> Unit,
) {
    OutlinedButton(
        onClick = onClick,
        shape = RoundedCornerShape(9.dp),
        border = BorderStroke(
            1.dp,
            if (primary) K50iColors.PrimaryWhite else K50iColors.BorderStrong,
        ),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = if (primary) K50iColors.PrimaryWhite else K50iColors.SurfaceElevated,
            contentColor = if (primary) K50iColors.OnPrimaryBlack else K50iColors.TextPrimary,
        ),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 5.dp),
        modifier = Modifier.height(34.dp),
    ) {
        Icon(
            painter = painterResource(iconRes),
            contentDescription = null,
            modifier = Modifier.size(14.dp),
        )
        Spacer(modifier = Modifier.width(5.dp))
        Text(label, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun EmptyStateCard(
    title: String,
    subtitle: String,
    ctaLabel: String?,
    onCtaClick: (() -> Unit)?,
) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(1.dp, K50iColors.BorderSubtle),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(subtitle, style = MaterialTheme.typography.bodySmall)
            if (ctaLabel != null && onCtaClick != null) {
                Spacer(modifier = Modifier.height(6.dp))
                Button(
                    onClick = onCtaClick,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = K50iColors.PrimaryWhite,
                        contentColor = K50iColors.OnPrimaryBlack,
                    ),
                ) {
                    Text(ctaLabel, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

@Composable
private fun FullScreenImagePreviewDialog(
    item: FeedItem,
    baseUrl: String,
    token: String,
    onDismiss: () -> Unit,
    onDownload: () -> Unit,
) {
    val context = LocalContext.current
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color(0xF2000000))
                .padding(16.dp),
        ) {
            AsyncImage(
                model = ImageRequest.Builder(context)
                    .data("$baseUrl/api/files/${Uri.encode(item.id)}")
                    .addHeader("x-device-token", token)
                    .build(),
                contentDescription = item.downloadFileName,
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .fillMaxSize()
                    .padding(vertical = 52.dp),
            )

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .align(Alignment.TopCenter),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = item.downloadFileName,
                    color = K50iColors.TextPrimary,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = onDismiss) {
                    Icon(
                        imageVector = Icons.Default.Close,
                        contentDescription = "Close preview",
                        tint = K50iColors.TextPrimary,
                    )
                }
            }

            Button(
                onClick = onDownload,
                colors = ButtonDefaults.buttonColors(
                    containerColor = K50iColors.PrimaryWhite,
                    contentColor = K50iColors.OnPrimaryBlack,
                ),
                modifier = Modifier.align(Alignment.BottomCenter),
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_download),
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text("Save to Downloads", fontWeight = FontWeight.Bold)
            }
        }
    }
}

private fun copyToAndroidClipboard(context: Context, text: String) {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    clipboard.setPrimaryClip(ClipData.newPlainText("K50i Drop", text))
}

private fun formatIsoTimestamp(iso: String): String {
    if (iso.isBlank()) return ""
    return try {
        val instant = Instant.parse(iso)
        val local = instant.atZone(ZoneId.systemDefault())
        DateTimeFormatter.ofPattern("HH:mm").format(local)
    } catch (_: Exception) {
        iso.take(16)
    }
}
