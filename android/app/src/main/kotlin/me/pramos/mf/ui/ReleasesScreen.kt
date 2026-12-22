package me.pramos.mf.ui

import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import me.pramos.mf.Load
import me.pramos.mf.nextEpisode
import uniffi.mf_android.Show
import uniffi.mf_android.Torrent

@Composable
fun ReleasesScreen(
    show: Show,
    releases: Load<List<Torrent>>,
    onPlay: (Torrent) -> Unit,
    onRetry: () -> Unit,
) = Ambient(show.tint) {
    Row(Modifier.fillMaxSize().padding(start = 58.dp), horizontalArrangement = Arrangement.spacedBy(40.dp)) {
        Column(Modifier.width(220.dp).padding(top = 48.dp)) {
            Cover(show, Modifier.fillMaxWidth().aspectRatio(2f / 3f).clip(RoundedCornerShape(12.dp)))
            Spacer(Modifier.height(16.dp))
            Text("Episode ${show.nextEpisode}", style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(2.dp))
            Text(
                show.title,
                style = MaterialTheme.typography.bodyMedium,
                color = TextSecondary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        when (releases) {
            Load.Loading -> Column(
                Modifier.padding(top = 48.dp, end = 58.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Placeholder(Modifier.width(200.dp).height(28.dp))
                repeat(6) { Placeholder(Modifier.fillMaxWidth().height(68.dp)) }
            }
            is Load.Failed -> Message("No releases found", releases.message, "Search again", onRetry)
            is Load.Ready -> {
                val (exact, others) = releases.value.partition { it.exactEpisode }
                LazyColumn(
                    contentPadding = PaddingValues(top = 48.dp, bottom = 28.dp, end = 58.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (exact.isNotEmpty()) {
                        item { Heading("Choose a release") }
                        releases(exact, focusFirst = true, onPlay)
                    }
                    if (others.isNotEmpty()) {
                        item { Heading("Other episodes", Modifier.padding(top = if (exact.isEmpty()) 0.dp else 20.dp)) }
                        releases(others, focusFirst = exact.isEmpty(), onPlay)
                    }
                }
            }
        }
    }
}

@Composable
private fun Heading(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.headlineSmall, modifier = modifier.padding(bottom = 8.dp))

private fun LazyListScope.releases(releases: List<Torrent>, focusFirst: Boolean, onPlay: (Torrent) -> Unit) =
    itemsIndexed(releases) { index, release ->
        Release(
            release,
            onClick = { onPlay(release) },
            modifier = if (focusFirst && index == 0) Modifier.initialFocus() else Modifier,
        )
    }

private val GroupPrefix = Regex("""^\[([^]]+)]\s*(.+)$""")

@Composable
private fun Release(release: Torrent, onClick: () -> Unit, modifier: Modifier) {
    val title = release.title.removeSuffix(".mkv")
    val match = GroupPrefix.find(title)
    val group = match?.groupValues?.get(1)
    val name = match?.groupValues?.get(2) ?: title
    Surface(
        onClick = onClick,
        modifier = modifier.fillMaxWidth(),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(12.dp)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.02f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = TextPrimary.copy(alpha = 0.06f),
            contentColor = TextPrimary,
            focusedContainerColor = TextPrimary,
            focusedContentColor = Background,
        ),
    ) {
        val quiet = LocalContentColor.current.copy(alpha = 0.7f)
        Row(
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                if (group != null) Text(group, style = MaterialTheme.typography.titleMedium)
                Text(
                    name,
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (group == null) LocalContentColor.current else quiet,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Column(horizontalAlignment = Alignment.End) {
                Text(if (release.seeders == 1u) "1 seeder" else "${release.seeders} seeders", style = MaterialTheme.typography.labelLarge)
                val mark = if (release.trusted) "Trusted" else if (release.remake) "Remake" else null
                if (mark != null) Text(mark, style = MaterialTheme.typography.bodySmall, color = quiet)
            }
        }
    }
}
