package me.pramos.mf

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import me.pramos.mf.ui.MfUi

class MainActivity : ComponentActivity() {
    private val model: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { MfUi(model) }
    }

    override fun onStart() {
        super.onStart()
        model.onForeground()
    }

    // The screensaver also stops the activity, so playback pauses here and doesn't end.
    override fun onStop() {
        super.onStop()
        model.player?.pause(true)
    }
}
