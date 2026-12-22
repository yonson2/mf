package me.pramos.mf.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.core.graphics.toColorInt
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Typography
import androidx.tv.material3.darkColorScheme
import uniffi.mf_android.Show

val Background = Color(0xFF0B0C10)
val Raised = Color(0xFF1A1C23)
val TextPrimary = Color(0xFFF2F3F5)
val TextSecondary = Color(0xFFB3B7C2)

/** The TV defaults, with tighter letters and stronger headings. */
private val MfTypography = Typography().run {
    fun TextStyle.heading() = copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.01).em)
    fun TextStyle.text() = copy(letterSpacing = 0.em)
    copy(
        displaySmall = displaySmall.heading(),
        headlineLarge = headlineLarge.heading(),
        headlineMedium = headlineMedium.heading(),
        headlineSmall = headlineSmall.heading(),
        titleLarge = titleLarge.heading(),
        titleMedium = titleMedium.text(),
        bodyLarge = bodyLarge.text(),
        bodyMedium = bodyMedium.text(),
        bodySmall = bodySmall.text(),
        labelLarge = labelLarge.text(),
    )
}

/** The TV safe area. */
val ScreenPadding = PaddingValues(horizontal = 58.dp, vertical = 28.dp)

/** The main color of the cover art, which tints the background of the show's screens. */
val Show.tint: Color
    get() = coverColor?.let { runCatching { Color(it.toColorInt()) }.getOrNull() } ?: Color(0xFF4A5470)

@Composable
fun MfTheme(content: @Composable () -> Unit) {
    val colors = darkColorScheme(
        primary = TextPrimary,
        onPrimary = Background,
        background = Background,
        onBackground = TextPrimary,
        surface = Background,
        onSurface = TextPrimary,
        surfaceVariant = Raised,
        onSurfaceVariant = TextSecondary,
        border = TextPrimary,
    )
    MaterialTheme(colorScheme = colors, typography = MfTypography) {
        CompositionLocalProvider(LocalContentColor provides TextPrimary, content = content)
    }
}
