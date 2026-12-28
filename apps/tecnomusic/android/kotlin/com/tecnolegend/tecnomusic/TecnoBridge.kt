package com.tecnolegend.tecnomusic

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.HapticFeedbackConstants
import dev.dioxus.main.MainActivity
import java.lang.ref.WeakReference

/** Snapshot of what the Rust player is doing, pushed by `onPlayback`. */
data class NowPlaying(
    val title: String,
    val artist: String,
    val album: String,
    val artPath: String,
    val playing: Boolean,
    val positionMs: Long,
    val durationMs: Long,
    val updatedAt: Long,
) {
    /** Same song details as `o`, whatever the position or play state. */
    fun sameSong(o: NowPlaying?): Boolean =
        o != null && title == o.title && artist == o.artist && album == o.album &&
            artPath == o.artPath && durationMs == o.durationMs
}

/**
 * The seam between Kotlin and the Rust core (`apps/tecnomusic/src/android.rs`).
 * Rust calls the static methods below from its own threads, so everything that
 * touches Android UI or services hops onto the main looper first.
 */
@SuppressLint("StaticFieldLeak")
object TecnoBridge {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var app: Context
    private var activity: WeakReference<MainActivity> = WeakReference(null)

    @Volatile var nowPlaying: NowPlaying? = null
        private set

    /** Island-over-other-apps enabled in settings and permitted. */
    @Volatile var overlayWanted = false
        private set

    /** True while the activity is visible; the overlay island only shows when it is not. */
    @Volatile var inForeground = false
        private set

    @JvmStatic external fun nativeInit(
        files: String,
        cache: String,
        music: String,
        downloads: String,
        hasMedia: Boolean,
        hasOverlay: Boolean,
    )

    @JvmStatic external fun nativeCommand(cmd: String)

    fun attach(activity: MainActivity) {
        app = activity.applicationContext
        this.activity = WeakReference(activity)
        DiscordPresence.reattach(activity)
        // The whole phone: internal storage plus any SD card or USB drive. The
        // scanner skips app data, camera and screenshot folders and hides
        // duplicate copies and sound effects.
        val roots = mutableListOf(Environment.getExternalStorageDirectory())
        java.io.File("/storage").listFiles()?.forEach {
            if (it.isDirectory && it.canRead() && it.name != "emulated" && it.name != "self") roots.add(it)
        }
        val music = roots.map { it.absolutePath }.joinToString("|")
        val downloads = app.filesDir.resolve("downloads").apply { mkdirs() }
        nativeInit(
            app.filesDir.absolutePath,
            app.cacheDir.absolutePath,
            music,
            downloads.absolutePath,
            hasMediaPermission(app),
            Settings.canDrawOverlays(app),
        )
        watchNetwork()
    }

    private var netCallback: ConnectivityManager.NetworkCallback? = null

    /** Online/offline follows the phone's connection; there is no manual switch. */
    private fun watchNetwork() {
        if (netCallback != null) return
        val cm = app.getSystemService(ConnectivityManager::class.java) ?: return
        fun online(caps: NetworkCapabilities?) =
            caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) =
                nativeCommand(if (online(cm.getNetworkCapabilities(network))) "net:1" else "net:0")
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) =
                nativeCommand(if (online(caps)) "net:1" else "net:0")
            override fun onLost(network: Network) = nativeCommand("net:0")
            override fun onUnavailable() = nativeCommand("net:0")
        }
        runCatching { cm.registerDefaultNetworkCallback(cb) }.onSuccess { netCallback = cb }
        nativeCommand(if (online(cm.getNetworkCapabilities(cm.activeNetwork))) "net:1" else "net:0")
    }

    fun setForeground(visible: Boolean) {
        inForeground = visible
        IslandOverlay.refresh(app)
    }

    fun mediaPermissions(): Array<String> = buildList {
        if (Build.VERSION.SDK_INT >= 33) {
            add(Manifest.permission.READ_MEDIA_AUDIO)
            add(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            add(Manifest.permission.READ_EXTERNAL_STORAGE)
        }
    }.toTypedArray()

    fun hasMediaPermission(ctx: Context): Boolean {
        val perm = if (Build.VERSION.SDK_INT >= 33) {
            Manifest.permission.READ_MEDIA_AUDIO
        } else {
            Manifest.permission.READ_EXTERNAL_STORAGE
        }
        return ctx.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED
    }

    /** Rust → Kotlin: the current track and play state changed (or a 5 s heartbeat). */
    @JvmStatic
    fun onPlayback(
        title: String,
        artist: String,
        album: String,
        artPath: String,
        playing: Boolean,
        positionMs: Long,
        durationMs: Long,
        overlayEnabled: Boolean,
    ) {
        val np = NowPlaying(
            title, artist, album, artPath, playing, positionMs, durationMs,
            android.os.SystemClock.elapsedRealtime(),
        )
        main.post {
            val redraw = !np.sameSong(nowPlaying) || np.playing != nowPlaying?.playing
            nowPlaying = np
            if (redraw) PlayerWidget.refresh(app, np)
            overlayWanted = overlayEnabled
            if (playing) {
                PlaybackService.start(app)
            }
            PlaybackService.update(np)
            IslandOverlay.refresh(app)
        }
    }

    /** Rust → Kotlin: what the Discord profile should show; an empty title clears it. */
    @JvmStatic
    fun onDiscord(title: String, artist: String, album: String, image: String, start: Long, end: Long) =
        DiscordPresence.show(activity.get(), title, artist, album, image, start, end)

    /** Rust → Kotlin: permission prompts, overlay switch, haptics, back-to-home. */
    @JvmStatic
    fun request(kind: String) {
        main.post {
            val act = activity.get()
            when (kind) {
                "media" -> act?.requestMedia()
                "overlay" -> act?.let {
                    it.startActivity(
                        Intent(
                            Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                            Uri.parse("package:${it.packageName}"),
                        ),
                    )
                }
                "overlay_on" -> {
                    overlayWanted = Settings.canDrawOverlays(app)
                    IslandOverlay.refresh(app)
                }
                "overlay_off" -> {
                    overlayWanted = false
                    IslandOverlay.refresh(app)
                }
                "shake_on" -> setShake(true)
                "shake_off" -> setShake(false)
                "haptic" -> act?.window?.decorView?.performHapticFeedback(
                    HapticFeedbackConstants.CONTEXT_CLICK,
                )
                "background" -> act?.moveTaskToBack(true)
            }
        }
    }

    private var shakeListener: SensorEventListener? = null

    /** Shake the phone twice to skip to the next song. */
    private fun setShake(on: Boolean) {
        val sm = app.getSystemService(Context.SENSOR_SERVICE) as? SensorManager ?: return
        shakeListener?.let { sm.unregisterListener(it) }
        shakeListener = null
        if (!on) return
        val accel = sm.getDefaultSensor(Sensor.TYPE_ACCELEROMETER) ?: return
        val l = object : SensorEventListener {
            private var first = 0L
            private var last = 0L
            override fun onSensorChanged(e: SensorEvent) {
                val g = Math.sqrt((e.values[0] * e.values[0] + e.values[1] * e.values[1] + e.values[2] * e.values[2]).toDouble()) / 9.81
                if (g < 2.6) return
                val now = System.currentTimeMillis()
                if (now - last < 1500) return
                if (now - first in 120..700) {
                    last = now
                    first = 0
                    command("next")
                } else {
                    first = now
                }
            }
            override fun onAccuracyChanged(s: Sensor?, a: Int) {}
        }
        sm.registerListener(l, accel, SensorManager.SENSOR_DELAY_GAME)
        shakeListener = l
    }

    fun command(cmd: String) {
        try {
            nativeCommand(cmd)
        } catch (_: UnsatisfiedLinkError) {
            // Library not loaded yet (service restarted without the activity).
        }
    }

    fun openApp(ctx: Context): Intent =
        Intent(ctx, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
}
