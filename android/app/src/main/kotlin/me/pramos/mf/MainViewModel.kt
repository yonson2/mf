package me.pramos.mf

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.mf_android.MfClient
import uniffi.mf_android.MfException
import uniffi.mf_android.Pairing
import uniffi.mf_android.Qr
import uniffi.mf_android.Show
import uniffi.mf_android.Stream
import uniffi.mf_android.StreamStats
import uniffi.mf_android.Torrent
import uniffi.mf_android.cleanupDownloads
import uniffi.mf_android.searchTorrents
import uniffi.mf_android.startPairing
import uniffi.mf_android.startStream

sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data class Ready<T>(val value: T) : Load<T>
    data class Failed(val message: String) : Load<Nothing>
}

sealed interface Screen {
    data object SignIn : Screen
    data object Home : Screen
    data class Releases(val show: Show) : Screen
    data class Playback(val show: Show, val release: Torrent) : Screen
}

class SignInCode(val url: String, val qr: Qr)

val Show.nextEpisode get() = progress + 1

class MainViewModel(app: Application) : AndroidViewModel(app) {
    private val prefs = app.getSharedPreferences("mf", Context.MODE_PRIVATE)
    private var client: MfClient? = prefs.getString(TOKEN, null)?.let(::MfClient)

    var screen by mutableStateOf(if (client == null) Screen.SignIn else Screen.Home)
        private set
    var signInCode by mutableStateOf<Load<SignInCode>>(Load.Loading)
        private set
    var shows by mutableStateOf<Load<List<Show>>>(Load.Loading)
        private set
    var focusedShow by mutableIntStateOf(0)
    var releases by mutableStateOf<Load<List<Torrent>>>(Load.Loading)
        private set
    var player by mutableStateOf<Player?>(null)
        private set
    var streamStats by mutableStateOf<StreamStats?>(null)
        private set
    var playbackError by mutableStateOf<String?>(null)
        private set
    /** A short message on top of any screen. */
    var notice by mutableStateOf<String?>(null)
        private set

    private var signInJob: Job? = null
    private var showsJob: Job? = null
    private var releasesJob: Job? = null
    private var playbackJob: Job? = null
    private var noticeJob: Job? = null

    fun onForeground() {
        when (screen) {
            Screen.SignIn -> if (signInJob?.isActive != true) startSignIn()
            Screen.Home -> refreshShows()
            else -> {}
        }
    }

    fun startSignIn() {
        signInJob?.cancel()
        signInCode = Load.Loading
        signInJob = viewModelScope.launch {
            var pairing: Pairing? = null
            try {
                pairing = startPairing()
                signInCode = Load.Ready(SignInCode(pairing.url(), pairing.qr()))
                val token = pairing.waitForToken()
                prefs.edit { putString(TOKEN, token) }
                client = MfClient(token)
                shows = Load.Loading
                screen = Screen.Home
                refreshShows()
                // Lets the phone receive its last page before the server closes.
                delay(2.seconds)
            } catch (e: MfException) {
                signInCode = Load.Failed(e.text)
            } finally {
                pairing?.close()
            }
        }
    }

    fun refreshShows() {
        val client = client ?: return
        if (shows is Load.Failed) shows = Load.Loading
        showsJob?.cancel()
        showsJob = viewModelScope.launch {
            try {
                showLoaded(client.newShows())
            } catch (e: MfException.Unauthorized) {
                signOut()
            } catch (e: MfException) {
                if (shows is Load.Ready) notify(e.text) else shows = Load.Failed(e.text)
            }
        }
    }

    /** Keeps the focus on the same show, or on the same place if that show is gone. */
    private fun showLoaded(new: List<Show>) {
        val old = (shows as? Load.Ready)?.value
        if (old == new) return
        val focusedId = old?.getOrNull(focusedShow)?.entryId
        val index = new.indexOfFirst { it.entryId == focusedId }
        focusedShow = if (index >= 0) index else focusedShow.coerceIn(0, maxOf(new.lastIndex, 0))
        shows = Load.Ready(new)
    }

    private fun signOut() {
        prefs.edit { remove(TOKEN) }
        client = null
        screen = Screen.SignIn
        startSignIn()
    }

    fun markWatched(show: Show) = updateList("Episode ${show.nextEpisode} marked as watched") {
        it.setProgress(show.entryId, show.nextEpisode)
    }

    fun drop(show: Show) = updateList("${show.title} dropped") { it.dropShow(show.entryId) }

    private fun updateList(done: String, update: suspend (MfClient) -> Unit) {
        val client = client ?: return
        viewModelScope.launch {
            try {
                update(client)
                notify(done)
                refreshShows()
            } catch (e: MfException) {
                notify(e.text)
            }
        }
    }

    fun openReleases(show: Show) {
        screen = Screen.Releases(show)
        searchReleases(show)
    }

    fun searchReleases(show: Show) {
        releases = Load.Loading
        releasesJob?.cancel()
        releasesJob = viewModelScope.launch {
            releases = try {
                Load.Ready(searchTorrents(show))
            } catch (e: MfException) {
                Load.Failed(e.text)
            }
        }
    }

    fun play(show: Show, release: Torrent) {
        screen = Screen.Playback(show, release)
        playbackError = null
        streamStats = null
        val previous = playbackJob
        playbackJob = viewModelScope.launch {
            // The previous playback may still be deleting the same files.
            previous?.join()
            var stream: Stream? = null
            try {
                stream = startStream(release.link)
                val player = Player(getApplication(), stream.url())
                this@MainViewModel.player = player
                watch(show, stream, player)
                closePlayback()
            } catch (e: MfException) {
                playbackError = e.text
            } finally {
                withContext(NonCancellable) { release(stream) }
            }
        }
    }

    /** Returns when the episode ends. */
    private suspend fun watch(show: Show, stream: Stream, player: Player) {
        var watchedSeconds = 0
        while (!player.ended) {
            delay(1.seconds)
            streamStats = stream.stats()
            player.error?.let { throw MfException.Failed(it) }
            if (player.paused || player.buffering) continue
            watchedSeconds++
            if (watchedSeconds == WATCHED_AFTER_SECONDS) {
                markWatched(show)
            }
        }
    }

    private suspend fun release(stream: Stream?) {
        val player = player
        this.player = null
        withContext(Dispatchers.IO) {
            player?.close()
            runCatching {
                if (stream == null) cleanupDownloads() else stream.use { it.stop() }
            }
        }
    }

    /** Leaves the player. */
    fun closePlayback() {
        screen = Screen.Home
        refreshShows()
        playbackJob?.cancel()
    }

    /** Leaves a failed playback to pick another release. */
    fun backToReleases(show: Show) {
        screen = Screen.Releases(show)
    }

    fun back() {
        releasesJob?.cancel()
        screen = Screen.Home
    }

    private fun notify(message: String) {
        notice = message
        noticeJob?.cancel()
        noticeJob = viewModelScope.launch {
            delay(4.seconds)
            notice = null
        }
    }

    private companion object {
        const val TOKEN = "anilist_token"

        /** The same rule as the desktop player. */
        const val WATCHED_AFTER_SECONDS = 300
    }
}

private val MfException.text get() = message ?: "Something went wrong"
