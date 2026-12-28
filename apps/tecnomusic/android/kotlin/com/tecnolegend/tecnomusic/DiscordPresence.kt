package com.tecnolegend.tecnomusic

import android.app.Activity
import android.os.Handler
import android.os.HandlerThread
import android.util.Log

/**
 * Shows the playing song on the listener's Discord profile through Discord's
 * Social SDK, which talks to the Discord app on the same phone. No Discord
 * sign-in, and no token ever reaches TecnoMusic.
 *
 * The SDK is optional at build time (see `cargo xtask android`), so it is only
 * reached by reflection and through `libtecnodiscord.so`. Nothing is loaded
 * until the listener turns the setting on.
 */
object DiscordPresence {
    private const val TAG = "TecnoDiscord"
    private const val TICK_MS = 500L
    /** Ticks to keep going after clearing, so the SDK can deliver it. */
    private const val TICKS_AFTER_CLEAR = 20

    private enum class State { New, Ready, Failed }

    private var state = State.New
    private var ticksLeft = 0

    // Every SDK call is made on this one thread.
    private val worker by lazy { Handler(HandlerThread("tm-discord").apply { start() }.looper) }

    @JvmStatic private external fun nativeStart(appId: Long)
    @JvmStatic private external fun nativeShow(
        title: ByteArray,
        artist: ByteArray,
        album: ByteArray,
        image: ByteArray,
        start: Long,
        end: Long,
    )
    @JvmStatic private external fun nativeClear()
    @JvmStatic private external fun nativeTick()

    fun show(activity: Activity?, title: String, artist: String, album: String, image: String, start: Long, end: Long) {
        val appId = BuildConfig.DISCORD_APP_ID
        if (appId == 0L) return
        worker.post {
            if (title.isEmpty() && state != State.Ready) return@post
            if (!ready(activity, appId)) return@post
            if (title.isEmpty()) {
                nativeClear()
                ticksLeft = TICKS_AFTER_CLEAR
            } else {
                nativeShow(
                    title.toByteArray(), artist.toByteArray(), album.toByteArray(), image.toByteArray(),
                    start, end,
                )
                ticksLeft = Int.MAX_VALUE
            }
            worker.removeCallbacks(tick)
            worker.post(tick)
        }
    }

    private val tick = object : Runnable {
        override fun run() {
            nativeTick()
            if (ticksLeft != Int.MAX_VALUE) ticksLeft--
            if (ticksLeft > 0) worker.postDelayed(this, TICK_MS)
        }
    }

    private fun ready(activity: Activity?, appId: Long): Boolean {
        if (state == State.New && activity != null) {
            state = try {
                System.loadLibrary("tecnodiscord")
                Class.forName("com.discord.socialsdk.DiscordSocialSdkInit")
                    .getMethod("setEngineActivity", Activity::class.java)
                    .invoke(null, activity)
                nativeStart(appId)
                State.Ready
            } catch (e: ReflectiveOperationException) {
                Log.w(TAG, "Discord's SDK did not start", e)
                State.Failed
            } catch (e: LinkageError) {
                Log.w(TAG, "Discord's SDK did not load", e)
                State.Failed
            }
        }
        return state == State.Ready
    }
}
