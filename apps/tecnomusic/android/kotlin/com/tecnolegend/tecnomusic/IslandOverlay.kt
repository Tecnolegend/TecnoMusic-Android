package com.tecnolegend.tecnomusic

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.abs

/**
 * The Floating player over other apps: a small black pill at the top of the
 * screen with the artwork, the title, play/pause and next, and a hairline of
 * progress. Off by default; shown only while the setting is on, the overlay
 * permission is granted, a track is loaded and TecnoMusic is not on screen.
 * Tap opens the app; a horizontal swipe skips; dragging down moves it.
 */
@SuppressLint("StaticFieldLeak", "ClickableViewAccessibility")
object IslandOverlay {
    private const val PAUSED_HIDE_MS = 2 * 60 * 1000L

    private val main = Handler(Looper.getMainLooper())
    private var root: FrameLayout? = null
    private var params: WindowManager.LayoutParams? = null
    private lateinit var art: ImageView
    private lateinit var title: TextView
    private lateinit var artist: TextView
    private lateinit var toggle: ImageView
    private lateinit var progress: View
    private lateinit var track: FrameLayout
    private var artPath: String? = null
    private var pausedAt = 0L
    private val ticker = object : Runnable {
        override fun run() {
            updateProgress()
            main.postDelayed(this, 1000)
        }
    }

    fun refresh(ctx: Context) {
        val np = TecnoBridge.nowPlaying
        val now = SystemClock.elapsedRealtime()
        if (np?.playing == true) pausedAt = 0 else if (pausedAt == 0L) pausedAt = now
        val show = np != null &&
            TecnoBridge.overlayWanted &&
            !TecnoBridge.inForeground &&
            Settings.canDrawOverlays(ctx) &&
            (np.playing || now - pausedAt < PAUSED_HIDE_MS)
        if (!show) {
            hide(ctx)
            return
        }
        if (root == null) create(ctx.applicationContext)
        bind(np!!)
        if (!np.playing) {
            main.removeCallbacks(hideLater)
            main.postDelayed(hideLater, PAUSED_HIDE_MS)
        }
    }

    private val hideLater = Runnable { root?.let { refresh(it.context) } }

    private fun dp(ctx: Context, v: Int) = (v * ctx.resources.displayMetrics.density).toInt()

    private fun create(ctx: Context) {
        val wm = ctx.getSystemService(WindowManager::class.java)
        val topInset = wm.currentWindowMetrics.windowInsets
            .getInsetsIgnoringVisibility(WindowInsets.Type.statusBars()).top

        val pill = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(ctx, 6), dp(ctx, 6), dp(ctx, 8), dp(ctx, 6))
            background = GradientDrawable().apply {
                setColor(Color.BLACK)
                cornerRadius = dp(ctx, 26).toFloat()
                setStroke(dp(ctx, 1), Color.argb(40, 255, 255, 255))
            }
            elevation = dp(ctx, 8).toFloat()
        }
        art = ImageView(ctx).apply {
            scaleType = ImageView.ScaleType.CENTER_CROP
            background = GradientDrawable().apply {
                setColor(ctx.getColor(R.color.tecno_red))
                cornerRadius = dp(ctx, 10).toFloat()
            }
            clipToOutline = true
        }
        pill.addView(art, LinearLayout.LayoutParams(dp(ctx, 36), dp(ctx, 36)))

        val texts = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(ctx, 10), 0, dp(ctx, 8), 0)
        }
        title = TextView(ctx).apply {
            setTextColor(Color.WHITE)
            textSize = 13f
            typeface = Typeface.DEFAULT_BOLD
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        artist = TextView(ctx).apply {
            setTextColor(Color.argb(170, 255, 255, 255))
            textSize = 11f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        texts.addView(title)
        texts.addView(artist)
        pill.addView(texts, LinearLayout.LayoutParams(dp(ctx, 150), ViewGroup.LayoutParams.WRAP_CONTENT))

        toggle = button(ctx, R.drawable.ic_tm_play, R.string.tm_play) { TecnoBridge.command("toggle") }
        pill.addView(toggle, LinearLayout.LayoutParams(dp(ctx, 38), dp(ctx, 38)))
        val next = button(ctx, R.drawable.ic_tm_next, R.string.tm_next) { TecnoBridge.command("next") }
        pill.addView(next, LinearLayout.LayoutParams(dp(ctx, 38), dp(ctx, 38)))

        track = FrameLayout(ctx)
        progress = View(ctx).apply { setBackgroundColor(ctx.getColor(R.color.tecno_red)) }
        track.addView(progress, FrameLayout.LayoutParams(0, dp(ctx, 2)))

        val frame = FrameLayout(ctx).apply {
            addView(pill, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(
                track,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(ctx, 2), Gravity.BOTTOM).apply {
                    leftMargin = dp(ctx, 22)
                    rightMargin = dp(ctx, 22)
                    bottomMargin = dp(ctx, 3)
                },
            )
            alpha = 0f
            scaleX = 0.6f
            scaleY = 0.6f
        }

        val lp = WindowManager.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            y = topInset + dp(ctx, 6)
            title = "TecnoMusic island"
        }
        attachGestures(ctx, frame, wm, lp)
        try {
            wm.addView(frame, lp)
        } catch (e: RuntimeException) {
            android.util.Log.w("TecnoMusic", "island overlay refused: $e")
            return
        }
        root = frame
        params = lp
        frame.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(260).start()
        main.post(ticker)
    }

    private fun button(ctx: Context, icon: Int, label: Int, onTap: () -> Unit) = ImageView(ctx).apply {
        setImageResource(icon)
        setColorFilter(Color.WHITE)
        contentDescription = ctx.getString(label)
        setPadding(dp(ctx, 8), dp(ctx, 8), dp(ctx, 8), dp(ctx, 8))
        isClickable = true
        setOnClickListener {
            performHapticFeedback(android.view.HapticFeedbackConstants.CONTEXT_CLICK)
            onTap()
        }
    }

    private fun attachGestures(ctx: Context, view: View, wm: WindowManager, lp: WindowManager.LayoutParams) {
        var downX = 0f
        var downY = 0f
        var startY = 0
        var moved = false
        val slop = dp(ctx, 10)
        view.setOnTouchListener { v, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = e.rawX
                    downY = e.rawY
                    startY = lp.y
                    moved = false
                }
                MotionEvent.ACTION_MOVE -> {
                    val dy = e.rawY - downY
                    if (abs(dy) > slop && abs(dy) > abs(e.rawX - downX)) {
                        moved = true
                        lp.y = (startY + dy).toInt().coerceAtLeast(0)
                        wm.updateViewLayout(v, lp)
                    } else if (abs(e.rawX - downX) > slop) {
                        moved = true
                        v.translationX = (e.rawX - downX) * 0.4f
                    }
                }
                MotionEvent.ACTION_UP -> {
                    val dx = e.rawX - downX
                    v.animate().translationX(0f).setDuration(180).start()
                    if (abs(dx) > dp(ctx, 60) && abs(dx) > abs(e.rawY - downY)) {
                        TecnoBridge.command(if (dx < 0) "next" else "prev")
                    } else if (!moved) {
                        ctx.startActivity(TecnoBridge.openApp(ctx))
                    }
                }
                MotionEvent.ACTION_CANCEL -> v.animate().translationX(0f).setDuration(180).start()
            }
            true
        }
    }

    private fun bind(np: NowPlaying) {
        title.text = np.title
        artist.text = np.artist
        toggle.setImageResource(if (np.playing) R.drawable.ic_tm_pause else R.drawable.ic_tm_play)
        toggle.contentDescription = root?.context?.getString(if (np.playing) R.string.tm_pause else R.string.tm_play)
        if (artPath != np.artPath) {
            artPath = np.artPath
            val bmp = np.artPath.takeIf { it.isNotEmpty() }?.let {
                runCatching {
                    BitmapFactory.decodeFile(it, BitmapFactory.Options().apply { inSampleSize = 4 })
                }.getOrNull()
            }
            if (bmp != null) art.setImageBitmap(bmp) else art.setImageResource(R.drawable.tm_art_fallback)
        }
        updateProgress()
    }

    private fun updateProgress() {
        val np = TecnoBridge.nowPlaying ?: return
        val width = track.width
        if (width == 0 || np.durationMs <= 0) return
        val pos = np.positionMs + if (np.playing) SystemClock.elapsedRealtime() - np.updatedAt else 0
        val frac = (pos.toFloat() / np.durationMs).coerceIn(0f, 1f)
        val lp = progress.layoutParams
        lp.width = (width * frac).toInt()
        progress.layoutParams = lp
    }

    private fun hide(ctx: Context) {
        val view = root ?: return
        main.removeCallbacks(ticker)
        main.removeCallbacks(hideLater)
        root = null
        params = null
        artPath = null
        val wm = ctx.getSystemService(WindowManager::class.java)
        view.animate().alpha(0f).scaleX(0.6f).scaleY(0.6f).setDuration(180).withEndAction {
            runCatching { wm.removeView(view) }
        }.start()
    }
}
