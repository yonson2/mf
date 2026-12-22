package me.pramos.mf.ui

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Border
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import me.pramos.mf.Load
import me.pramos.mf.MainViewModel
import me.pramos.mf.nextEpisode
import uniffi.mf_android.Show

private const val COLUMNS = 6
private val Gap = 20.dp
private val FadeHeight = 20.dp
private val PosterShape = RoundedCornerShape(10.dp)
private val OkKeys = setOf(Key.DirectionCenter, Key.Enter, Key.NumPadEnter)

@Composable
fun HomeScreen(model: MainViewModel) {
    when (val shows = model.shows) {
        Load.Loading -> LoadingHome()
        is Load.Failed ->
            Message("Can't load your list", shows.message, "Try again", model::refreshShows)
        is Load.Ready ->
            if (shows.value.isEmpty()) {
                Message(
                    "You're all caught up",
                    "New episodes of the shows on your AniList watching list appear here.",
                    "Check again",
                    model::refreshShows,
                )
            } else {
                ShowGrid(model, shows.value)
            }
    }
}

@Composable
private fun ShowGrid(model: MainViewModel, shows: List<Show>) {
    var options by remember { mutableStateOf<Show?>(null) }
    val focused = shows[model.focusedShow.coerceIn(shows.indices)]
    val grid = rememberLazyGridState(initialFirstVisibleItemIndex = model.focusedShow)

    Ambient(focused.tint) {
        Column(Modifier.fillMaxSize()) {
            Hero(focused)
            LazyVerticalGrid(
                columns = GridCells.Fixed(COLUMNS),
                state = grid,
                contentPadding = PaddingValues(start = 58.dp, end = 58.dp, top = FadeHeight, bottom = 28.dp),
                horizontalArrangement = Arrangement.spacedBy(Gap),
                verticalArrangement = Arrangement.spacedBy(Gap),
                modifier = Modifier.fillMaxSize().fadeTop(),
            ) {
                itemsIndexed(shows, key = { _, show -> show.entryId }) { index, show ->
                    val focus = if (index == model.focusedShow) Modifier.initialFocus(shows) else Modifier
                    Poster(
                        show = show,
                        onClick = { model.openReleases(show) },
                        onLongClick = { options = show },
                        modifier = Modifier
                            .animateItem()
                            .then(focus)
                            .onFocusChanged { if (it.isFocused) model.focusedShow = index },
                    )
                }
            }
        }
    }

    options?.let { show ->
        ShowOptions(
            show = show,
            onDismiss = { options = null },
            onWatched = { options = null; model.markWatched(show) },
            onDrop = { options = null; model.drop(show) },
        )
    }
}

/** Fades the posters out where they scroll under the header. */
private fun Modifier.fadeTop() = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.verticalGradient(listOf(Color.Transparent, Color.Black), endY = FadeHeight.toPx()),
            blendMode = BlendMode.DstIn,
        )
    }

@Composable
private fun Hero(show: Show) {
    Crossfade(show, Modifier.fillMaxWidth().height(148.dp), label = "hero") { current ->
        Column(
            modifier = Modifier.fillMaxSize().padding(start = 58.dp, end = 58.dp, top = 28.dp),
            verticalArrangement = Arrangement.Bottom,
        ) {
            Text(
                current.title,
                style = MaterialTheme.typography.headlineLarge,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.width(680.dp),
            )
            Spacer(Modifier.height(6.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    current.availability,
                    style = MaterialTheme.typography.titleMedium,
                    color = TextSecondary,
                )
                Text(
                    "Hold OK for options",
                    style = MaterialTheme.typography.bodyMedium,
                    color = TextSecondary,
                )
            }
        }
    }
}

private val Show.newEpisodes get() = latest - progress

private val Show.availability: String
    get() = when (newEpisodes) {
        1 -> "Episode $nextEpisode is out"
        else -> "Episodes $nextEpisode to $latest are out"
    }

@Composable
private fun Poster(show: Show, onClick: () -> Unit, onLongClick: () -> Unit, modifier: Modifier) {
    Card(
        onClick = onClick,
        onLongClick = onLongClick,
        modifier = modifier
            .aspectRatio(2f / 3f)
            .semantics { contentDescription = "${show.title}. ${show.availability}" },
        shape = CardDefaults.shape(PosterShape),
        scale = CardDefaults.scale(focusedScale = 1.08f),
        border = CardDefaults.border(
            focusedBorder = Border(BorderStroke(3.dp, TextPrimary), shape = PosterShape),
        ),
    ) {
        Box(Modifier.fillMaxSize()) {
            Cover(show, Modifier.fillMaxSize())
            Text(
                "${show.newEpisodes}",
                style = MaterialTheme.typography.labelLarge,
                color = Background,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(8.dp)
                    .background(TextPrimary, RoundedCornerShape(6.dp))
                    .padding(horizontal = 8.dp, vertical = 2.dp),
            )
        }
    }
}

@Composable
private fun ShowOptions(
    show: Show,
    onDismiss: () -> Unit,
    onWatched: () -> Unit,
    onDrop: () -> Unit,
) = Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false)) {
    var confirmDrop by remember { mutableStateOf(false) }
    // OK is still down from the hold that opened the dialog. Its release must not click a button.
    var newPress by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .onPreviewKeyEvent { event ->
                if (event.key !in OkKeys) return@onPreviewKeyEvent false
                if (event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) newPress = true
                !newPress
            }
            .width(560.dp)
            .background(Raised, RoundedCornerShape(20.dp))
            .padding(24.dp),
        horizontalArrangement = Arrangement.spacedBy(24.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(show, Modifier.width(132.dp).aspectRatio(2f / 3f))
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(
                if (confirmDrop) "Drop ${show.title}?" else show.title,
                style = MaterialTheme.typography.titleLarge,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            if (confirmDrop) {
                Text(
                    "It moves to the Dropped list on AniList.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = TextSecondary,
                )
                PillButton("Keep watching", onDismiss, Modifier.initialFocus())
                PillButton("Drop show", onDrop)
            } else {
                PillButton("Mark episode ${show.nextEpisode} as watched", onWatched, Modifier.initialFocus())
                PillButton("Drop show", { confirmDrop = true })
            }
        }
    }
}

@Composable
private fun LoadingHome() {
    Column(Modifier.fillMaxSize().padding(start = 58.dp, end = 58.dp, top = 80.dp)) {
        Placeholder(Modifier.width(360.dp).height(32.dp))
        Spacer(Modifier.height(12.dp))
        Placeholder(Modifier.width(180.dp).height(18.dp))
        Spacer(Modifier.height(26.dp))
        LazyVerticalGrid(
            columns = GridCells.Fixed(COLUMNS),
            horizontalArrangement = Arrangement.spacedBy(Gap),
            verticalArrangement = Arrangement.spacedBy(Gap),
            userScrollEnabled = false,
        ) {
            items(2 * COLUMNS) { Placeholder(Modifier.aspectRatio(2f / 3f)) }
        }
    }
}
