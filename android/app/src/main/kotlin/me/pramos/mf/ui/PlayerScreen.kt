package me.pramos.mf.ui

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.ListItem
import androidx.tv.material3.ListItemDefaults
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import java.util.Locale
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay
import me.pramos.mf.MainViewModel
import me.pramos.mf.Player
import me.pramos.mf.Screen
import me.pramos.mf.Track
import me.pramos.mf.TrackType
import me.pramos.mf.nextEpisode
import uniffi.mf_android.Show
import uniffi.mf_android.StreamStats

private const val SEEK_SECONDS = 10

@Composable
fun PlayerScreen(model: MainViewModel, screen: Screen.Playback) {
    val error = model.playbackError
    val player = model.player
    if (error != null) {
        BackHandler { model.backToReleases(screen.show) }
        Message("Can't play this release", error, "Choose another release") {
            model.backToReleases(screen.show)
        }
        return
    }
    BackHandler(onBack = model::closePlayback)
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (player != null) {
            Video(player)
            Controls(player, screen.show, model.streamStats)
        }
        if (player == null || player.buffering) {
            Buffering(model.streamStats, Modifier.align(Alignment.Center))
        }
    }
}

@Composable
private fun Video(player: Player) {
    AndroidView(
        modifier = Modifier.fillMaxSize(),
        factory = { context ->
            SurfaceView(context).apply {
                holder.addCallback(object : SurfaceHolder.Callback {
                    override fun surfaceCreated(holder: SurfaceHolder) = player.attach(holder.surface)

                    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) =
                        player.resize(width, height)

                    override fun surfaceDestroyed(holder: SurfaceHolder) = player.detach()
                })
            }
        },
        update = { it.keepScreenOn = !player.paused },
    )
}

@Composable
private fun Buffering(stats: StreamStats?, modifier: Modifier) {
    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Spinner()
        val text = if (stats == null || stats.peers == 0u) {
            "Looking for peers"
        } else {
            "%.1f MB/s from %d peers".format(Locale.US, stats.speed, stats.peers.toInt())
        }
        Text(text, style = MaterialTheme.typography.bodyLarge)
    }
}

@Composable
private fun Controls(player: Player, show: Show, stats: StreamStats?) {
    var visible by remember { mutableStateOf(false) }
    /** Counts the key presses, because each one restarts the timer that hides the controls. */
    var presses by remember { mutableIntStateOf(0) }
    /** Where the user is seeking to. mpv only seeks when the presses stop. */
    var target by remember { mutableStateOf<Int?>(null) }
    var panel by remember { mutableStateOf<TrackType?>(null) }
    val firstButton = remember { FocusRequester() }

    LaunchedEffect(target) {
        val seconds = target ?: return@LaunchedEffect
        delay(400.milliseconds)
        player.seekTo(seconds)
        target = null
    }
    LaunchedEffect(visible, presses, player.paused, panel) {
        if (visible && !player.paused && panel == null) {
            delay(4.seconds)
            visible = false
        }
    }

    fun seek(direction: Int, event: KeyEvent) {
        // Holding the key goes faster.
        val step = if (event.nativeKeyEvent.repeatCount > 8) 3 * SEEK_SECONDS else SEEK_SECONDS
        target = ((target ?: player.position) + direction * step).coerceIn(0, maxOf(player.duration - 1, 0))
    }

    /** The keys that work the same with and without visible controls. */
    fun playbackKey(event: KeyEvent): Boolean {
        when (event.key) {
            Key.MediaPlayPause, Key.Spacebar -> player.pause(!player.paused)
            Key.MediaPlay -> player.pause(false)
            Key.MediaPause -> player.pause(true)
            Key.MediaRewind -> seek(-1, event)
            Key.MediaFastForward -> seek(1, event)
            else -> return false
        }
        return true
    }

    fun seekBarKey(event: KeyEvent): Boolean {
        when (event.key) {
            Key.DirectionLeft -> seek(-1, event)
            Key.DirectionRight -> seek(1, event)
            Key.DirectionCenter, Key.Enter, Key.NumPadEnter ->
                if (event.nativeKeyEvent.repeatCount == 0) player.pause(!player.paused)
            else -> return false
        }
        return true
    }

    BackHandler(enabled = visible) { visible = false }
    Box(
        Modifier
            .fillMaxSize()
            .onPreviewKeyEvent { event ->
                if (event.type != KeyEventType.KeyDown || event.key == Key.Back) return@onPreviewKeyEvent false
                presses++
                when {
                    playbackKey(event) -> visible = true
                    visible -> return@onPreviewKeyEvent false
                    seekBarKey(event) || event.key == Key.DirectionUp || event.key == Key.DirectionDown ->
                        visible = true
                    else -> return@onPreviewKeyEvent false
                }
                true
            },
    ) {
        // Holds the focus while the controls are hidden.
        if (!visible) Box(Modifier.initialFocus().focusable())

        AnimatedVisibility(visible, enter = fadeIn(), exit = fadeOut()) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            0.45f to Color.Transparent,
                            1f to Color.Black.copy(alpha = 0.85f),
                        ),
                    )
                    .padding(ScreenPadding),
                verticalArrangement = Arrangement.Bottom,
            ) {
                Text(
                    show.title,
                    style = MaterialTheme.typography.headlineSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "Episode ${show.nextEpisode}",
                    style = MaterialTheme.typography.titleMedium,
                    color = TextSecondary,
                )
                Spacer(Modifier.height(16.dp))
                SeekBar(
                    position = target ?: player.position,
                    duration = player.duration,
                    buffered = player.buffered,
                    paused = player.paused,
                    modifier = Modifier
                        .initialFocus()
                        .focusProperties { down = firstButton }
                        .onKeyEvent { it.type == KeyEventType.KeyDown && seekBarKey(it) },
                )
                Spacer(Modifier.height(16.dp))
                Row(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PillButton("Subtitles", { panel = TrackType.Subtitles }, Modifier.focusRequester(firstButton))
                    PillButton("Audio", { panel = TrackType.Audio })
                    Spacer(Modifier.weight(1f))
                    if (stats != null && stats.speed >= 0.1) {
                        Text(
                            "%.1f MB/s".format(Locale.US, stats.speed),
                            style = MaterialTheme.typography.bodyMedium,
                            color = TextSecondary,
                        )
                    }
                }
            }
        }
    }

    panel?.let { type ->
        val tracks by produceState<List<Track>?>(null, type) { value = player.tracks(type) }
        TrackPanel(
            type = type,
            tracks = tracks ?: return@let,
            onSelect = { player.select(type, it); panel = null },
            onDismiss = { panel = null },
        )
    }
}

@Composable
private fun SeekBar(position: Int, duration: Int, buffered: Int, paused: Boolean, modifier: Modifier) {
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    Column(
        modifier
            .focusable(interactionSource = interactions)
            .semantics {
                contentDescription = "Position"
                stateDescription = "${clock(position)} of ${clock(duration)}, ${if (paused) "paused" else "playing"}"
            },
    ) {
        Box(
            Modifier.fillMaxWidth().height(16.dp).drawBehind {
                val height = (if (focused) 6.dp else 4.dp).toPx()
                val top = (size.height - height) / 2
                fun bar(fraction: Float, color: Color) = drawRoundRect(
                    color = color,
                    topLeft = Offset(0f, top),
                    size = Size(size.width * fraction.coerceIn(0f, 1f), height),
                    cornerRadius = CornerRadius(height / 2),
                )
                val total = maxOf(duration, 1).toFloat()
                bar(1f, TextPrimary.copy(alpha = 0.2f))
                bar(buffered / total, TextPrimary.copy(alpha = 0.3f))
                bar(position / total, TextPrimary)
                if (focused) {
                    val x = size.width * (position / total).coerceIn(0f, 1f)
                    drawCircle(TextPrimary, 8.dp.toPx(), Offset(x, size.height / 2))
                }
            },
        )
        Spacer(Modifier.height(4.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            val state = if (paused) "  Paused" else ""
            Text(clock(position) + state, style = MaterialTheme.typography.labelLarge)
            Text(clock(duration), style = MaterialTheme.typography.labelLarge, color = TextSecondary)
        }
    }
}

private fun clock(seconds: Int): String {
    val hours = seconds / 3600
    val rest = "%02d:%02d".format(Locale.US, seconds / 60 % 60, seconds % 60)
    return if (hours > 0) "$hours:$rest" else rest
}

@Composable
private fun TrackPanel(
    type: TrackType,
    tracks: List<Track>,
    onSelect: (Track) -> Unit,
    onDismiss: () -> Unit,
) = Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false)) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) {
        LazyColumn(
            modifier = Modifier
                .fillMaxHeight()
                .width(360.dp)
                .background(Raised, RoundedCornerShape(topStart = 20.dp, bottomStart = 20.dp)),
            contentPadding = PaddingValues(horizontal = 20.dp, vertical = 28.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            item {
                Text(
                    type.name,
                    style = MaterialTheme.typography.headlineSmall,
                    modifier = Modifier.padding(start = 16.dp, bottom = 12.dp),
                )
            }
            items(tracks) { track ->
                ListItem(
                    selected = track.selected,
                    onClick = { onSelect(track) },
                    modifier = if (track.selected) Modifier.initialFocus() else Modifier,
                    colors = ListItemDefaults.colors(
                        selectedContainerColor = Color.Transparent,
                        selectedContentColor = TextPrimary,
                        focusedContainerColor = TextPrimary,
                        focusedContentColor = Background,
                        focusedSelectedContainerColor = TextPrimary,
                        focusedSelectedContentColor = Background,
                    ),
                    trailingContent = {
                        if (track.selected) Box(Modifier.size(8.dp).background(LocalContentColor.current, CircleShape))
                    },
                    headlineContent = { Text(track.label, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                )
            }
        }
    }
}
