package com.pedrada.player.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** Mesma paleta do player desktop (tema padrão). */
object PedradaColors {
    val Background = Color(0xFF0E1116)
    val Panel = Color(0xFF161A21)
    val Hover = Color(0xFF20262F)
    val Accent = Color(0xFF1DB954)
    val AccentDark = Color(0xFF17A347)
    val Text = Color(0xFFE8EAED)
    val Muted = Color(0xFF8A919C)
    val Track = Color(0xFF2A313B)
    val RowActive = Color(0xFF1D2A22)
    val OnAccent = Color(0xFF06130A)
    val Danger = Color(0xFFFF6B6B)
}

private val PedradaScheme = darkColorScheme(
    primary = PedradaColors.Accent,
    onPrimary = PedradaColors.OnAccent,
    primaryContainer = PedradaColors.AccentDark,
    onPrimaryContainer = PedradaColors.OnAccent,
    secondary = PedradaColors.Muted,
    onSecondary = PedradaColors.Background,
    background = PedradaColors.Background,
    onBackground = PedradaColors.Text,
    surface = PedradaColors.Panel,
    onSurface = PedradaColors.Text,
    surfaceVariant = PedradaColors.Hover,
    onSurfaceVariant = PedradaColors.Muted,
    outline = PedradaColors.Track,
    error = PedradaColors.Danger,
)

@Composable
fun PedradaTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = PedradaScheme,
        content = content,
    )
}
