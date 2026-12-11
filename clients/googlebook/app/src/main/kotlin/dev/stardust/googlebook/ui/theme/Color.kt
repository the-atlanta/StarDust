package dev.stardust.googlebook.ui.theme

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color

// Fallback-палитра Stardust, когда динамический цвет недоступен.
private val Purple = Color(0xFF6750A4)
private val PurpleContainer = Color(0xFFEADDFF)
private val OnPurpleContainer = Color(0xFF21005D)

val LightColors = lightColorScheme(
    primary = Purple,
    primaryContainer = PurpleContainer,
    onPrimaryContainer = OnPurpleContainer,
)

val DarkColors = darkColorScheme(
    primary = Color(0xFFD0BCFF),
    primaryContainer = Color(0xFF4F378B),
    onPrimaryContainer = Color(0xFFEADDFF),
)
