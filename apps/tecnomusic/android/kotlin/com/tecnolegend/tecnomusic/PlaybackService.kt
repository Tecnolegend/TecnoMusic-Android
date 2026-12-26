package com.tecnolegend.tecnomusic

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager

/**
 * Foreground `mediaPlayback` service: keeps the process alive while music
 * plays, owns the MediaSession (lock screen, headset buttons, Bluetooth,
 * Android Auto-style controllers), the media notification, audio focus and
 * the becoming-noisy (headphones unplugged) pause. Playback itself happens in
 * the Rust engine; this class only mirrors its state and forwards commands.
 */
class PlaybackService : Service() {
    private lateinit var session: MediaSession
    private lateinit var audio: AudioManager
    private lateinit var focusRequest: AudioFocusRequest
    private var wakeLock: PowerManager.WakeLock? = null
    private val handler = Handler(Looper.getMainLooper())

    private var current: NowPlaying? = null
    private var shown: NowPlaying? = null
    private var art: Pair<String, Bitmap?>? = null
    private var fallback: Bitmap? = null
    private var wasPlaying = false
    private var resumeOnGain = false
    private var noisyRegistered = false

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                TecnoBridge.command("pause")
            }
        }
    }

    private val idleStop = Runnable { shutdown() }

    override fun onCreate() {
        super.onCreate()
        instance = this
        audio = getSystemService(AudioManager::class.java)
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.tm_channel_playback), NotificationManager.IMPORTANCE_LOW)
                .apply {
                    setShowBadge(false)
                    description = getString(R.string.tm_channel_playback_desc)
                },
        )
        session = MediaSession(this, "TecnoMusic").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = TecnoBridge.command("play")
                override fun onPause() = TecnoBridge.command("pause")
                override fun onStop() = TecnoBridge.command("pause")
                override fun onSkipToNext() = TecnoBridge.command("next")
                override fun onSkipToPrevious() = TecnoBridge.command("prev")
                override fun onSeekTo(pos: Long) = TecnoBridge.command("seek:$pos")
            })
            setSessionActivity(openIntent())
            isActive = true
        }
        focusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setWillPauseWhenDucked(false)
            .setOnAudioFocusChangeListener(::onFocusChange, handler)
            .build()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Must reach startForeground promptly whatever the action.
        goForeground()
        when (intent?.action) {
            null -> TecnoBridge.nowPlaying?.let { apply(it) }
            ACTION_TOGGLE -> TecnoBridge.command("toggle")
            ACTION_NEXT -> TecnoBridge.command("next")
            ACTION_PREV -> TecnoBridge.command("prev")
            ACTION_STOP -> {
                TecnoBridge.command("pause")
                shutdown()
            }
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onTaskRemoved(rootIntent: Intent?) {
        // Swiping the app away keeps music going; a paused player just goes away.
        if (current?.playing != true) shutdown()
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        releaseFocus()
        setNoisy(false)
        wakeLock?.takeIf { it.isHeld }?.release()
        session.isActive = false
        session.release()
        instance = null
        super.onDestroy()
    }

    private fun goForeground() {
        startForeground(NOTIFICATION_ID, buildNotification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
    }

    private fun shutdown() {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    fun apply(np: NowPlaying) {
        // A position update every few seconds must not resend the cover or
        // rebuild the notification.
        val newSong = !np.sameSong(shown)
        val redraw = newSong || np.playing != shown?.playing
        current = np
        shown = np
        if (newSong) {
            session.setMetadata(
                MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, np.title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, np.artist)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, np.album)
                    .putLong(MediaMetadata.METADATA_KEY_DURATION, np.durationMs)
                    .apply { artwork(np.artPath)?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }
                    .build(),
            )
        }
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or
                        PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO or
                        PlaybackState.ACTION_STOP,
                )
                .setState(
                    if (np.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    np.positionMs,
                    if (np.playing) 1f else 0f,
                    np.updatedAt,
                )
                .build(),
        )

        if (np.playing && !wasPlaying) {
            handler.removeCallbacks(idleStop)
            if (audio.requestAudioFocus(focusRequest) == AudioManager.AUDIOFOCUS_REQUEST_FAILED) {
                TecnoBridge.command("pause")
            }
            setNoisy(true)
            acquireWakeLock()
        } else if (!np.playing && wasPlaying) {
            setNoisy(false)
            wakeLock?.takeIf { it.isHeld }?.release()
            // Keep the notification for a while so playback can be resumed, then go.
            handler.removeCallbacks(idleStop)
            handler.postDelayed(idleStop, IDLE_STOP_MS)
        }
        // Long listening: the wake lock is bounded, so renew it with every song.
        if (np.playing && newSong) acquireWakeLock()
        wasPlaying = np.playing
        if (redraw) {
            getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, buildNotification())
        }
    }

    private fun onFocusChange(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeOnGain = false
                TecnoBridge.command("pause")
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                resumeOnGain = current?.playing == true
                TecnoBridge.command("pause")
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (resumeOnGain) TecnoBridge.command("play")
                resumeOnGain = false
            }
        }
    }

    private fun releaseFocus() {
        audio.abandonAudioFocusRequest(focusRequest)
    }

    private fun setNoisy(on: Boolean) {
        if (on && !noisyRegistered) {
            registerReceiver(noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), RECEIVER_NOT_EXPORTED)
            noisyRegistered = true
        } else if (!on && noisyRegistered) {
            unregisterReceiver(noisy)
            noisyRegistered = false
        }
    }

    private fun acquireWakeLock() {
        val lock = wakeLock ?: getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "TecnoMusic:playback")
            .apply { setReferenceCounted(false) }
            .also { wakeLock = it }
        // Renewed with every song; bounded so a stuck state can't drain the battery.
        lock.acquire(WAKE_LOCK_MS)
    }

    /** The song's cover, or the TecnoMusic logo, so the lock screen, the
     *  notification and the system's media pill never show a blank tile. */
    private fun artwork(path: String): Bitmap? = coverOf(path) ?: fallbackArt()

    private fun fallbackArt(): Bitmap? =
        fallback ?: runCatching { BitmapFactory.decodeResource(resources, R.drawable.tm_art_fallback) }
            .getOrNull()
            .also { fallback = it }

    private fun coverOf(path: String): Bitmap? {
        if (path.isEmpty()) return null
        art?.let { (p, bmp) -> if (p == path) return bmp }
        val bmp = runCatching {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(path, bounds)
            var sample = 1
            while (bounds.outWidth / (sample * 2) >= 512) sample *= 2
            BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample })
        }.getOrNull()
        art = path to bmp
        return bmp
    }

    private fun openIntent(): PendingIntent =
        PendingIntent.getActivity(
            this, 0, TecnoBridge.openApp(this),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    private fun action(name: String, code: Int): PendingIntent =
        PendingIntent.getService(
            this, code, Intent(this, PlaybackService::class.java).setAction(name),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    private fun buildNotification(): Notification {
        val np = current
        val playing = np?.playing == true
        val toggle = Notification.Action.Builder(
            Icon.createWithResource(this, if (playing) R.drawable.ic_tm_pause else R.drawable.ic_tm_play),
            getString(if (playing) R.string.tm_pause else R.string.tm_play),
            action(ACTION_TOGGLE, 1),
        ).build()
        val prev = Notification.Action.Builder(
            Icon.createWithResource(this, R.drawable.ic_tm_prev), getString(R.string.tm_previous), action(ACTION_PREV, 2),
        ).build()
        val next = Notification.Action.Builder(
            Icon.createWithResource(this, R.drawable.ic_tm_next), getString(R.string.tm_next), action(ACTION_NEXT, 3),
        ).build()
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_tecnomusic)
            .setContentTitle(np?.title ?: getString(R.string.app_name))
            .setContentText(np?.artist ?: "")
            .setSubText(np?.album?.takeIf { it.isNotEmpty() })
            .setLargeIcon(np?.let { artwork(it.artPath) })
            .setContentIntent(openIntent())
            .setDeleteIntent(action(ACTION_STOP, 4))
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setOngoing(playing)
            .setShowWhen(false)
            .setColor(getColor(R.color.tecno_red))
            .addAction(prev)
            .addAction(toggle)
            .addAction(next)
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(session.sessionToken)
                    .setShowActionsInCompactView(0, 1, 2),
            )
            .build()
    }

    companion object {
        private const val CHANNEL = "playback"
        private const val NOTIFICATION_ID = 7
        private const val IDLE_STOP_MS = 10 * 60 * 1000L
        private const val WAKE_LOCK_MS = 3 * 60 * 60 * 1000L
        private const val ACTION_TOGGLE = "com.tecnolegend.tecnomusic.TOGGLE"
        private const val ACTION_NEXT = "com.tecnolegend.tecnomusic.NEXT"
        private const val ACTION_PREV = "com.tecnolegend.tecnomusic.PREV"
        private const val ACTION_STOP = "com.tecnolegend.tecnomusic.STOP"

        @Volatile private var instance: PlaybackService? = null

        fun start(ctx: Context) {
            if (instance != null) return
            try {
                ctx.startForegroundService(Intent(ctx, PlaybackService::class.java))
            } catch (e: IllegalStateException) {
                // Background start refused (Android 12+); the next play from the UI retries.
                android.util.Log.w("TecnoMusic", "playback service not started: $e")
            }
        }

        fun update(np: NowPlaying) {
            instance?.apply(np)
        }
    }
}
