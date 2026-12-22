package me.pramos.mf

import android.app.Application
import android.system.Os
import kotlin.concurrent.thread
import uniffi.mf_android.cleanupDownloads

class MfApp : Application() {
    override fun onCreate() {
        super.onCreate()
        // The Rust side finds its directories with these, and Android's defaults aren't writable.
        Os.setenv("TMPDIR", cacheDir.path, true)
        Os.setenv("HOME", filesDir.path, true)
        thread { runCatching { cleanupDownloads() } }
    }
}
