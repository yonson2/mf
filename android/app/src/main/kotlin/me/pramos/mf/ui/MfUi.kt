package me.pramos.mf.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import me.pramos.mf.MainViewModel
import me.pramos.mf.Screen

@Composable
fun MfUi(model: MainViewModel) = MfTheme {
    Box(Modifier.fillMaxSize().background(Background)) {
        AnimatedContent(
            targetState = model.screen,
            transitionSpec = { fadeIn(tween(250, delayMillis = 80)) togetherWith fadeOut(tween(120)) },
            label = "screen",
        ) { screen ->
            when (screen) {
                Screen.SignIn -> SignInScreen(model.signInCode, model::startSignIn)
                Screen.Home -> HomeScreen(model)
                is Screen.Releases -> {
                    BackHandler(onBack = model::back)
                    ReleasesScreen(
                        show = screen.show,
                        releases = model.releases,
                        onPlay = { model.play(screen.show, it) },
                        onRetry = { model.searchReleases(screen.show) },
                    )
                }
                is Screen.Playback -> PlayerScreen(model, screen)
            }
        }
        Notice(model.notice, Modifier.align(Alignment.TopCenter))
    }
}

@Composable
private fun Notice(message: String?, modifier: Modifier) {
    // Keeps the text while the notice animates out.
    var shown by remember { mutableStateOf("") }
    if (message != null) shown = message
    AnimatedVisibility(
        visible = message != null,
        modifier = modifier,
        enter = fadeIn() + slideInVertically { -it },
        exit = fadeOut() + slideOutVertically { -it },
    ) {
        Text(
            text = shown,
            style = MaterialTheme.typography.bodyMedium,
            color = Background,
            modifier = Modifier
                .padding(top = ScreenPadding.calculateTopPadding())
                .background(TextPrimary, CircleShape)
                .padding(horizontal = 20.dp, vertical = 10.dp),
        )
    }
}
