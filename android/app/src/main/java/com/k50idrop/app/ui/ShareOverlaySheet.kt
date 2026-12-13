package com.k50idrop.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.k50idrop.app.network.ProtocolParser

@Composable
fun ShareProgressCard(
    shareState: ShareTransferState,
    onRetry: (PendingSharePayload) -> Unit,
    onOpenPair: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (shareState is ShareTransferState.Idle) return

    val borderColor = when (shareState) {
        is ShareTransferState.Completed -> K50iColors.PrimaryWhite
        is ShareTransferState.Failed -> K50iColors.TextSecondary
        is ShareTransferState.WaitingForPair -> K50iColors.BorderStrong
        is ShareTransferState.Sending -> K50iColors.BorderStrong
        ShareTransferState.Idle -> K50iColors.BorderSubtle
    }

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = K50iColors.SurfaceDark,
        border = BorderStroke(1.dp, borderColor),
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp),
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
                    text = when (shareState) {
                        is ShareTransferState.Sending -> shareState.label
                        is ShareTransferState.Completed -> shareState.message
                        is ShareTransferState.WaitingForPair -> "Queued ${shareState.payload.summaryLabel}"
                        is ShareTransferState.Failed -> "Share transfer failed"
                        ShareTransferState.Idle -> ""
                    },
                    style = MaterialTheme.typography.titleMedium,
                    fontSize = 15.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                IconButton(onClick = onDismiss, modifier = Modifier.size(28.dp)) {
                    Icon(
                        imageVector = Icons.Default.Close,
                        contentDescription = "Dismiss",
                        tint = K50iColors.TextMuted,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }

            when (shareState) {
                is ShareTransferState.Sending -> {
                    val prog = shareState.progress
                    if (prog != null && prog.totalBytes > 0L) {
                        LinearProgressIndicator(
                            progress = { prog.fraction },
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(6.dp)
                                .clip(RoundedCornerShape(999.dp)),
                            color = K50iColors.PrimaryWhite,
                            trackColor = K50iColors.BorderSubtle,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = prog.fileName,
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                            Text(
                                text = "${prog.percent}% • ${ProtocolParser.formatBytes(prog.receivedBytes)}",
                                style = MaterialTheme.typography.bodySmall,
                                color = K50iColors.TextPrimary,
                            )
                        }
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

                is ShareTransferState.Completed -> {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(
                            imageVector = Icons.Default.Check,
                            contentDescription = null,
                            tint = K50iColors.PrimaryWhite,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(6.dp))
                        Text(
                            text = "Delivered to your PC",
                            style = MaterialTheme.typography.bodySmall,
                            color = K50iColors.TextSecondary,
                        )
                    }
                    OutlinedButton(
                        onClick = onDismiss,
                        shape = RoundedCornerShape(10.dp),
                        border = BorderStroke(1.dp, K50iColors.BorderStrong),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("Stay in Feed", fontSize = 12.sp, color = K50iColors.TextPrimary)
                    }
                }

                is ShareTransferState.WaitingForPair -> {
                    Text(
                        text = "Pair with your PC below or tap Auto-Probe—your shared item will upload automatically.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Button(
                        onClick = onOpenPair,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = K50iColors.PrimaryWhite,
                            contentColor = K50iColors.OnPrimaryBlack,
                        ),
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text("Pair Now", fontWeight = FontWeight.Bold)
                    }
                }

                is ShareTransferState.Failed -> {
                    Text(
                        text = shareState.error,
                        style = MaterialTheme.typography.bodySmall,
                        color = K50iColors.TextSecondary,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = { onRetry(shareState.payload) },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = K50iColors.PrimaryWhite,
                                contentColor = K50iColors.OnPrimaryBlack,
                            ),
                            shape = RoundedCornerShape(10.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Retry", fontWeight = FontWeight.Bold)
                        }
                        OutlinedButton(
                            onClick = onOpenPair,
                            border = BorderStroke(1.dp, K50iColors.BorderStrong),
                            shape = RoundedCornerShape(10.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Check Network", color = K50iColors.TextPrimary)
                        }
                    }
                }

                ShareTransferState.Idle -> Unit
            }
        }
    }
}
