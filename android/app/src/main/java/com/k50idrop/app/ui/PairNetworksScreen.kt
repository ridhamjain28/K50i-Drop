package com.k50idrop.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.k50idrop.app.R
import com.k50idrop.app.model.ProbeResult
import com.k50idrop.app.model.ServerProfile

@Composable
fun PairNetworksScreen(
    state: MainUiState,
    onScanQr: () -> Unit,
    onPairWithQrLink: (String, String) -> Unit,
    onPairWithPin: (url: String, pin: String, deviceName: String) -> Unit,
    onAutoProbe: () -> Unit,
    onActivateProfile: (String) -> Unit,
    onAddOrUpdateProfile: (editingId: String?, name: String, url: String) -> Unit,
    onDeleteProfile: (String) -> Unit,
    onUnpairAll: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var urlInput by remember { mutableStateOf(state.effectiveUrl) }
    var pinInput by remember { mutableStateOf("") }
    var deviceNameInput by remember { mutableStateOf(state.deviceName) }
    var qrLinkInput by remember { mutableStateOf("") }

    var showProfileDialog by remember { mutableStateOf(false) }
    var editingProfile by remember { mutableStateOf<ServerProfile?>(null) }
    var dialogPresetName by remember { mutableStateOf("Home Wi-Fi") }
    var dialogPresetUrl by remember { mutableStateOf("") }

    LaunchedEffect(state.effectiveUrl) {
        if (state.effectiveUrl.isNotBlank()) {
            urlInput = state.effectiveUrl
        }
    }

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // 1. Auto-Probe + QR Scan Hero Card
        item(key = "hero_actions") {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = K50iColors.SurfaceDark,
                border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(
                        text = "Pair & Switch PC Networks",
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Text(
                        text = "Save Home Wi-Fi, Hostel Wi-Fi, and Tailscale (100.x.y.z:3456) profiles. Auto-Probe connects to whichever responds first.",
                        style = MaterialTheme.typography.bodySmall,
                    )

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Button(
                            onClick = onAutoProbe,
                            enabled = !state.isProbing && state.profiles.isNotEmpty(),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = K50iColors.PrimaryWhite,
                                contentColor = K50iColors.OnPrimaryBlack,
                                disabledContainerColor = K50iColors.SurfaceElevated,
                                disabledContentColor = K50iColors.TextMuted,
                            ),
                            shape = RoundedCornerShape(12.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            if (state.isProbing) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                    color = K50iColors.OnPrimaryBlack,
                                )
                            } else {
                                Icon(
                                    painter = painterResource(R.drawable.ic_wifi_probe),
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            Spacer(modifier = Modifier.width(6.dp))
                            Text("Auto-Probe", fontWeight = FontWeight.Bold)
                        }

                        OutlinedButton(
                            onClick = onScanQr,
                            enabled = !state.isPairing,
                            shape = RoundedCornerShape(12.dp),
                            border = BorderStroke(1.dp, K50iColors.BorderStrong),
                            colors = ButtonDefaults.outlinedButtonColors(
                                containerColor = K50iColors.SurfaceElevated,
                                contentColor = K50iColors.TextPrimary,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(
                                painter = painterResource(R.drawable.ic_qr_scan),
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                            Text("Scan QR", fontWeight = FontWeight.SemiBold)
                        }
                    }

                    state.pairStatusMessage?.let { msg ->
                        Surface(
                            shape = RoundedCornerShape(10.dp),
                            color = K50iColors.SurfaceInput,
                            border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                text = msg,
                                style = MaterialTheme.typography.bodySmall,
                                color = K50iColors.TextSecondary,
                                modifier = Modifier.padding(10.dp),
                            )
                        }
                    }
                }
            }
        }

        // 2. Saved PC Network Profiles
        item(key = "profiles_header") {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Saved PC Profiles (${state.profiles.size})",
                    style = MaterialTheme.typography.titleMedium,
                )
                OutlinedButton(
                    onClick = {
                        editingProfile = null
                        dialogPresetName = "Home Wi-Fi"
                        dialogPresetUrl = ""
                        showProfileDialog = true
                    },
                    shape = RoundedCornerShape(10.dp),
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = K50iColors.SurfaceElevated,
                        contentColor = K50iColors.TextPrimary,
                    ),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(4.dp))
                    Text("Add Profile", fontSize = 12.sp)
                }
            }
        }

        if (state.profiles.isEmpty()) {
            item(key = "profiles_empty_presets") {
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
                        Text(
                            text = "Quick-add a network profile:",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            items(
                                listOf(
                                    "Home Wi-Fi" to "http://192.168.1.",
                                    "Hostel Wi-Fi" to "http://10.",
                                    "Tailscale" to "http://100.",
                                    "Hotspot" to "http://192.168.137.1:3456",
                                )
                            ) { (presetName, presetUrl) ->
                                OutlinedButton(
                                    onClick = {
                                        editingProfile = null
                                        dialogPresetName = presetName
                                        dialogPresetUrl = presetUrl
                                        showProfileDialog = true
                                    },
                                    shape = RoundedCornerShape(10.dp),
                                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                                    colors = ButtonDefaults.outlinedButtonColors(
                                        containerColor = K50iColors.SurfaceElevated,
                                        contentColor = K50iColors.TextPrimary,
                                    ),
                                ) {
                                    Text("+ $presetName", fontSize = 12.sp)
                                }
                            }
                        }
                    }
                }
            }
        } else {
            items(state.profiles, key = { it.id }) { profile ->
                val isActive = profile.id == state.activeProfile?.id
                val probe = state.probeResults[profile.id]
                ProfileCard(
                    profile = profile,
                    isActive = isActive,
                    probeResult = probe,
                    onActivate = { onActivateProfile(profile.id) },
                    onEdit = {
                        editingProfile = profile
                        dialogPresetName = profile.name
                        dialogPresetUrl = profile.url
                        showProfileDialog = true
                    },
                    onDelete = { onDeleteProfile(profile.id) },
                )
            }
        }

        // 3. Pair with 6-digit PIN
        item(key = "pin_pair_card") {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = K50iColors.SurfaceDark,
                border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = "Pair with 6-Digit PIN",
                        style = MaterialTheme.typography.titleMedium,
                    )

                    DarkTextField(
                        value = urlInput,
                        onValueChange = { urlInput = it },
                        label = "PC URL",
                        placeholder = "http://10.10.0.159:3456 or 100.x.y.z:3456",
                    )

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        DarkTextField(
                            value = pinInput,
                            onValueChange = { input ->
                                pinInput = input.filter { it.isDigit() }.take(6)
                            },
                            label = "6-Digit PIN",
                            placeholder = "123456",
                            keyboardType = KeyboardType.Number,
                            modifier = Modifier.weight(1f),
                        )
                        DarkTextField(
                            value = deviceNameInput,
                            onValueChange = { deviceNameInput = it },
                            label = "Device Name",
                            placeholder = "Redmi K50i",
                            modifier = Modifier.weight(1.2f),
                        )
                    }

                    Button(
                        onClick = { onPairWithPin(urlInput, pinInput, deviceNameInput) },
                        enabled = !state.isPairing,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = K50iColors.PrimaryWhite,
                            contentColor = K50iColors.OnPrimaryBlack,
                        ),
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (state.isPairing) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = K50iColors.OnPrimaryBlack,
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                        }
                        Text("Pair Device", fontWeight = FontWeight.Bold)
                    }
                }
            }
        }

        // 4. Pair by pasting QR link
        item(key = "qr_link_card") {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = K50iColors.SurfaceDark,
                border = BorderStroke(1.dp, K50iColors.BorderSubtle),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = "Paste QR / Pair Link",
                        style = MaterialTheme.typography.titleMedium,
                    )
                    DarkTextField(
                        value = qrLinkInput,
                        onValueChange = { qrLinkInput = it },
                        label = "QR Pair Link",
                        placeholder = "http://ip:3456/pair?t=...",
                    )
                    OutlinedButton(
                        onClick = {
                            onPairWithQrLink(qrLinkInput, deviceNameInput)
                            qrLinkInput = ""
                        },
                        enabled = qrLinkInput.isNotBlank() && !state.isPairing,
                        shape = RoundedCornerShape(12.dp),
                        border = BorderStroke(1.dp, K50iColors.BorderStrong),
                        colors = ButtonDefaults.outlinedButtonColors(
                            containerColor = K50iColors.SurfaceElevated,
                            contentColor = K50iColors.TextPrimary,
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("Pair with Link", fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }

        if (state.isPaired) {
            item(key = "unpair_button") {
                OutlinedButton(
                    onClick = onUnpairAll,
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, K50iColors.BorderStrong),
                    colors = ButtonDefaults.outlinedButtonColors(
                        containerColor = K50iColors.SurfaceElevated,
                        contentColor = K50iColors.TextSecondary,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("Unpair This Phone")
                }
            }
        }

        item(key = "networks_bottom_spacer") {
            Spacer(modifier = Modifier.height(12.dp))
        }
    }

    if (showProfileDialog) {
        ProfileEditorDialog(
            editingProfile = editingProfile,
            initialName = dialogPresetName,
            initialUrl = dialogPresetUrl,
            onDismiss = { showProfileDialog = false },
            onSave = { name, url ->
                onAddOrUpdateProfile(editingProfile?.id, name, url)
                showProfileDialog = false
            },
        )
    }
}

@Composable
private fun ProfileCard(
    profile: ServerProfile,
    isActive: Boolean,
    probeResult: ProbeResult?,
    onActivate: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(
            width = if (isActive) 1.5.dp else 1.dp,
            color = if (isActive) K50iColors.PrimaryWhite else K50iColors.BorderSubtle,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = profile.name,
                        style = MaterialTheme.typography.titleMedium,
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (isActive) {
                        Spacer(modifier = Modifier.width(6.dp))
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = K50iColors.PrimaryWhite,
                        ) {
                            Text(
                                text = "ACTIVE",
                                fontSize = 10.sp,
                                fontWeight = FontWeight.Bold,
                                color = K50iColors.OnPrimaryBlack,
                                modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                            )
                        }
                    }
                }
                Text(
                    text = profile.url,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                probeResult?.let { res ->
                    val statusColor = when {
                        res.reachable && res.authenticated -> K50iColors.TextPrimary
                        res.reachable -> K50iColors.TextSecondary
                        else -> K50iColors.TextMuted
                    }
                    val statusText = when {
                        res.reachable && res.authenticated -> "Reachable • ${res.latencyMs}ms • Paired"
                        res.reachable -> "Reachable • ${res.latencyMs}ms • Needs PIN"
                        else -> res.error ?: "Unreachable"
                    }
                    Text(
                        text = statusText,
                        fontSize = 11.sp,
                        color = statusColor,
                    )
                }
            }

            Row(verticalAlignment = Alignment.CenterVertically) {
                if (!isActive) {
                    IconButton(onClick = onActivate, modifier = Modifier.size(34.dp)) {
                        Icon(
                            imageVector = Icons.Default.Check,
                            contentDescription = "Activate profile",
                            tint = K50iColors.PrimaryWhite,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
                IconButton(onClick = onEdit, modifier = Modifier.size(34.dp)) {
                    Icon(
                        imageVector = Icons.Default.Edit,
                        contentDescription = "Edit profile",
                        tint = K50iColors.TextSecondary,
                        modifier = Modifier.size(17.dp),
                    )
                }
                IconButton(onClick = onDelete, modifier = Modifier.size(34.dp)) {
                    Icon(
                        imageVector = Icons.Default.Delete,
                        contentDescription = "Delete profile",
                        tint = K50iColors.TextMuted,
                        modifier = Modifier.size(17.dp),
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ProfileEditorDialog(
    editingProfile: ServerProfile?,
    initialName: String,
    initialUrl: String,
    onDismiss: () -> Unit,
    onSave: (String, String) -> Unit,
) {
    var name by remember { mutableStateOf(initialName) }
    var url by remember { mutableStateOf(initialUrl) }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = K50iColors.SurfaceDark,
        title = {
            Text(
                text = if (editingProfile == null) "Add PC Network Profile" else "Edit Profile",
                color = K50iColors.TextPrimary,
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(listOf("Home Wi-Fi", "Hostel Wi-Fi", "Tailscale", "Hotspot")) { preset ->
                        val selected = name == preset
                        FilterChip(
                            selected = selected,
                            onClick = {
                                name = preset
                                if (url.isBlank() && preset == "Tailscale") {
                                    url = "http://100."
                                }
                            },
                            label = { Text(preset, fontSize = 11.sp) },
                            colors = FilterChipDefaults.filterChipColors(
                                containerColor = K50iColors.SurfaceElevated,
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
                DarkTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = "Profile Name",
                    placeholder = "e.g. Tailscale",
                )
                DarkTextField(
                    value = url,
                    onValueChange = { url = it },
                    label = "PC URL",
                    placeholder = "e.g. http://100.x.y.z:3456",
                )
            }
        },
        confirmButton = {
            Button(
                onClick = { onSave(name, url) },
                enabled = name.isNotBlank() && url.isNotBlank(),
                colors = ButtonDefaults.buttonColors(
                    containerColor = K50iColors.PrimaryWhite,
                    contentColor = K50iColors.OnPrimaryBlack,
                ),
            ) {
                Text("Save", fontWeight = FontWeight.Bold)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text("Cancel", color = K50iColors.TextMuted)
            }
        },
    )
}

@Composable
private fun DarkTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String,
    keyboardType: KeyboardType = KeyboardType.Text,
    modifier: Modifier = Modifier,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label, fontSize = 12.sp) },
        placeholder = { Text(placeholder, color = K50iColors.TextMuted, fontSize = 13.sp) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = keyboardType),
        shape = RoundedCornerShape(12.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedContainerColor = K50iColors.SurfaceInput,
            unfocusedContainerColor = K50iColors.SurfaceInput,
            focusedBorderColor = K50iColors.PrimaryWhite,
            unfocusedBorderColor = K50iColors.BorderSubtle,
            focusedTextColor = K50iColors.TextPrimary,
            unfocusedTextColor = K50iColors.TextPrimary,
            focusedLabelColor = K50iColors.TextPrimary,
            unfocusedLabelColor = K50iColors.TextMuted,
            cursorColor = K50iColors.PrimaryWhite,
        ),
        modifier = modifier.fillMaxWidth(),
    )
}
