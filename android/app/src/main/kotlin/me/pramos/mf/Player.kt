package me.pramos.mf

import android.content.Context
import android.util.Log
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.jdtech.mpv.MPVLib
import dev.jdtech.mpv.MPVLib.MpvEvent
import dev.jdtech.mpv.MPVLib.MpvFormat
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext

/** `id` is null for "no track". */
data class Track(val id: Int?, val label: String, val selected: Boolean)

enum class TrackType(val mpvType: String, val property: String) {
    Audio("audio", "aid"),
    Subtitles("sub", "sid"),
}

/**
 * Plays `url` with libmpv once it has a surface. A call to mpv blocks for as long as a
 * decoder hangs, so all of them run on `thread` and never on the main thread.
 */
class Player(private val context: Context, private val url: String) :
    MPVLib.EventObserver, MPVLib.LogObserver {
    var position by mutableIntStateOf(0)
        private set
    var duration by mutableIntStateOf(0)
        private set
    /** The end of the part that mpv has already read, in seconds. */
    var buffered by mutableIntStateOf(0)
        private set
    var paused by mutableStateOf(false)
        private set
    /** False until the first frame after the start or a seek is ready. */
    private var ready by mutableStateOf(false)
    private var outOfData by mutableStateOf(false)
    val buffering get() = !ready || outOfData
    var ended by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    private val thread = Executors.newSingleThreadExecutor()
    private var mpv: MPVLib? = null
    private var loaded = false

    init {
        thread.execute(::start)
    }

    private fun start() {
        val config = File(context.filesDir, "mpv").apply { mkdirs() }
        // mpv uses this font for subtitles that don't bring their own.
        val font = File(config, "subfont.ttf")
        if (!font.exists()) File("/system/fonts/Roboto-Regular.ttf").copyTo(font)

        mpv = MPVLib.create(context)?.apply {
            setOptionString("config", "yes")
            setOptionString("config-dir", config.path)
            setOptionString("profile", "fast")
            setOptionString("vo", "gpu")
            setOptionString("gpu-context", "android")
            setOptionString("opengl-es", "yes")
            // Decoding straight to the screen shows green areas on the Google TV Streamer.
            setOptionString("hwdec", "mediacodec-copy")
            setOptionString("ao", "audiotrack,opensles")
            setOptionString("force-window", "no")
            setOptionString("osd-level", "0")
            setOptionString("osc", "no")
            setOptionString("ytdl", "no")
            setOptionString("slang", "${Locale.getDefault().language},en")
            setOptionString("demuxer-max-bytes", "64MiB")
            setOptionString("demuxer-max-back-bytes", "32MiB")
            // A read waits for the torrent, which can take long with few peers.
            setOptionString("network-timeout", "600")
            init()
            addLogObserver(this@Player)
            requestLogMessages("warn")
            addObserver(this@Player)
            observeProperty("time-pos", MpvFormat.MPV_FORMAT_INT64)
            observeProperty("duration", MpvFormat.MPV_FORMAT_INT64)
            observeProperty("demuxer-cache-time", MpvFormat.MPV_FORMAT_INT64)
            observeProperty("pause", MpvFormat.MPV_FORMAT_FLAG)
            observeProperty("paused-for-cache", MpvFormat.MPV_FORMAT_FLAG)
        }
        if (mpv == null) error = "The video player could not start"
    }

    fun attach(surface: Surface) = withMpv {
        attachSurface(surface)
        setOptionString("force-window", "yes")
        if (loaded) {
            setPropertyString("vo", "gpu")
        } else {
            loaded = true
            command(arrayOf("loadfile", url))
        }
    }

    fun resize(width: Int, height: Int) = withMpv {
        setPropertyString("android-surface-size", "${width}x$height")
    }

    /** Waits for mpv, because the surface is gone when this returns. */
    fun detach() {
        if (thread.isShutdown) return
        val detached = thread.submit {
            mpv?.apply {
                setPropertyString("vo", "null")
                setPropertyString("force-window", "no")
                detachSurface()
            }
        }
        runCatching { detached.get(2, TimeUnit.SECONDS) }
    }

    fun pause(pause: Boolean) = withMpv { setPropertyBoolean("pause", pause) }

    fun seekTo(seconds: Int) {
        position = seconds
        ready = false
        withMpv { command(arrayOf("seek", "$seconds", "absolute+keyframes")) }
    }

    suspend fun tracks(type: TrackType): List<Track> = withContext(thread.asCoroutineDispatcher()) {
        val mpv = mpv ?: return@withContext emptyList()
        val selected = mpv.getPropertyString(type.property)?.toIntOrNull()
        val tracks = (0 until (mpv.getPropertyInt("track-list/count") ?: 0))
            .filter { mpv.getPropertyString("track-list/$it/type") == type.mpvType }
            .mapNotNull { index ->
                val id = mpv.getPropertyInt("track-list/$index/id") ?: return@mapNotNull null
                val language = mpv.getPropertyString("track-list/$index/lang")
                    ?.let { Locale.forLanguageTag(it).displayLanguage }
                val title = mpv.getPropertyString("track-list/$index/title")
                val label = listOfNotNull(language, title).filter { it.isNotBlank() }.distinct()
                Track(id, label.joinToString(" · ").ifEmpty { "Track $id" }, id == selected)
            }
        if (type == TrackType.Audio) tracks else listOf(Track(null, "Off", selected == null)) + tracks
    }

    fun select(type: TrackType, track: Track) = withMpv {
        setPropertyString(type.property, track.id?.toString() ?: "no")
    }

    /** Waits for mpv to stop, unless it hangs. */
    fun close() {
        thread.execute {
            mpv?.removeObserver(this)
            mpv?.removeLogObserver(this)
            mpv?.destroy()
            mpv = null
        }
        thread.shutdown()
        thread.awaitTermination(5, TimeUnit.SECONDS)
    }

    private fun withMpv(action: MPVLib.() -> Unit) {
        // The surface can still report changes after `close`.
        if (!thread.isShutdown) thread.execute { mpv?.action() }
    }

    override fun eventProperty(property: String, value: Long) {
        when (property) {
            "time-pos" -> position = value.toInt()
            "duration" -> duration = value.toInt()
            "demuxer-cache-time" -> buffered = value.toInt()
        }
    }

    override fun eventProperty(property: String, value: Boolean) {
        when (property) {
            "pause" -> paused = value
            "paused-for-cache" -> outOfData = value
        }
    }

    override fun event(eventId: Int) {
        if (eventId == MpvEvent.MPV_EVENT_PLAYBACK_RESTART) ready = true
    }

    override fun eventEndFile(reason: Int, error: Int) {
        when (reason) {
            END_FILE_EOF -> ended = true
            END_FILE_ERROR -> this.error = "This release could not be played"
        }
    }

    override fun logMessage(prefix: String, level: Int, text: String) {
        Log.w("mpv", "[$prefix] ${text.trim()}")
    }

    private companion object {
        const val END_FILE_EOF = 0
        const val END_FILE_ERROR = 4
    }
}
