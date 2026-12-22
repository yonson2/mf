package me.pramos.mf.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import me.pramos.mf.Load
import me.pramos.mf.SignInCode
import uniffi.mf_android.Qr

@Composable
fun SignInScreen(code: Load<SignInCode>, onRetry: () -> Unit) = Ambient(Color(0xFF3D6FB4)) {
    if (code is Load.Failed) {
        Message("Can't start sign-in", code.message, "Try again", onRetry)
        return@Ambient
    }
    val ready = (code as? Load.Ready)?.value
    Row(
        modifier = Modifier.fillMaxSize().padding(ScreenPadding),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.width(440.dp)) {
            Text("Sign in with your phone", style = MaterialTheme.typography.displaySmall)
            Spacer(Modifier.height(16.dp))
            Text(
                "Scan the code with a phone on the same network. " +
                    "The page helps you copy your AniList token to this TV.",
                style = MaterialTheme.typography.bodyLarge,
                color = TextSecondary,
            )
            Spacer(Modifier.height(32.dp))
            Text("Or open this address", style = MaterialTheme.typography.labelLarge, color = TextSecondary)
            Spacer(Modifier.height(4.dp))
            Text(
                ready?.url?.removePrefix("http://").orEmpty(),
                style = MaterialTheme.typography.titleLarge,
            )
        }
        Box(
            Modifier.size(280.dp).background(Color.White, RoundedCornerShape(24.dp)),
            contentAlignment = Alignment.Center,
        ) {
            if (ready != null) QrCode(ready.qr, Modifier.size(224.dp))
        }
    }
}

@Composable
private fun QrCode(qr: Qr, modifier: Modifier) {
    Canvas(modifier.semantics { contentDescription = "QR code of the sign-in page" }) {
        val width = qr.width.toInt()
        // Whole pixels, so that no light lines show between the modules.
        val module = (size.minDimension / width).toInt().toFloat()
        val margin = ((size.minDimension - module * width) / 2).toInt()
        val dark = Path()
        qr.modules.forEachIndexed { index, isDark ->
            if (isDark) {
                val offset = Offset(margin + index % width * module, margin + index / width * module)
                dark.addRect(Rect(offset, Size(module, module)))
            }
        }
        drawContext.canvas.drawPath(dark, Paint().apply { color = Background; isAntiAlias = false })
    }
}
