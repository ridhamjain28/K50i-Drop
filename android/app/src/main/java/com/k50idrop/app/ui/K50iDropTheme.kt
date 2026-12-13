package com.k50idrop.app.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

object K50iColors {
    val BgDark = Color(0xFF000000)
    val SurfaceDark = Color(0xFF121212)
    val SurfaceElevated = Color(0xFF1C1C1E)
    val SurfaceInput = Color(0xFF0A0A0A)
    val BorderSubtle = Color(0xFF262626)
    val BorderStrong = Color(0xFF2C2C2E)

    val PrimaryWhite = Color(0xFFFFFFFF)
    val OnPrimaryBlack = Color(0xFF000000)

    val TextPrimary = Color(0xFFFFFFFF)
    val TextSecondary = Color(0xFFD4D4D8)
    val TextMuted = Color(0xFF98989D)

    // Tiny subtle dot for live connection state only
    val DotOnline = Color(0xFF34C759)
    val DotConnecting = Color(0xFF98989D)
    val DotOffline = Color(0xFF52525B)
}

private val K50iMonochromeScheme = darkColorScheme(
    primary = K50iColors.PrimaryWhite,
    onPrimary = K50iColors.OnPrimaryBlack,
    primaryContainer = K50iColors.SurfaceElevated,
    onPrimaryContainer = K50iColors.TextPrimary,
    secondary = K50iColors.TextSecondary,
    onSecondary = K50iColors.OnPrimaryBlack,
    secondaryContainer = K50iColors.SurfaceElevated,
    onSecondaryContainer = K50iColors.TextPrimary,
    background = K50iColors.BgDark,
    onBackground = K50iColors.TextPrimary,
    surface = K50iColors.SurfaceDark,
    onSurface = K50iColors.TextPrimary,
    surfaceVariant = K50iColors.SurfaceElevated,
    onSurfaceVariant = K50iColors.TextMuted,
    outline = K50iColors.BorderStrong,
    outlineVariant = K50iColors.BorderSubtle,
    error = K50iColors.TextPrimary,
    onError = K50iColors.OnPrimaryBlack,
)

private val K50iTypography = Typography(
    titleLarge = TextStyle(
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = (-0.3).sp,
        color = K50iColors.TextPrimary,
    ),
    titleMedium = TextStyle(
        fontSize = 16.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.1).sp,
        color = K50iColors.TextPrimary,
    ),
    bodyMedium = TextStyle(
        fontSize = 14.sp,
        lineHeight = 20.sp,
        color = K50iColors.TextPrimary,
    ),
    bodySmall = TextStyle(
        fontSize = 12.sp,
        lineHeight = 16.sp,
        color = K50iColors.TextMuted,
    ),
    labelMedium = TextStyle(
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        color = K50iColors.TextSecondary,
    ),
)

@Composable
fun K50iDropTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = K50iMonochromeScheme,
        typography = K50iTypography,
        content = content,
    )
}
