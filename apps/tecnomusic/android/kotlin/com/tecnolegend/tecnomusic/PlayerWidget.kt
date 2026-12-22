package com.tecnolegend.tecnomusic

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.view.View
import android.widget.RemoteViews

/**
 * Home-screen player: cover, song, previous / play / next. It is redrawn only
 * when the song or the play state changes, so it costs nothing in between.
 * While the app isn't running it shows the logo and opens the app when tapped.
 */
class PlayerWidget : AppWidgetProvider() {
    override fun onUpdate(ctx: Context, manager: AppWidgetManager, ids: IntArray) {
        manager.updateAppWidget(ids, views(ctx, TecnoBridge.nowPlaying))
    }

    override fun onReceive(ctx: Context, intent: Intent) {
        val cmd = when (intent.action) {
            ACTION_TOGGLE -> "toggle"
            ACTION_NEXT -> "next"
            ACTION_PREV -> "prev"
            else -> return super.onReceive(ctx, intent)
        }
        if (TecnoBridge.nowPlaying != null) {
            TecnoBridge.command(cmd)
        } else {
            // The app was closed since this was drawn: there is no player to talk to.
            refresh(ctx, null)
            runCatching { ctx.startActivity(TecnoBridge.openApp(ctx)) }
        }
    }

    companion object {
        private const val ACTION_TOGGLE = "com.tecnolegend.tecnomusic.widget.TOGGLE"
        private const val ACTION_NEXT = "com.tecnolegend.tecnomusic.widget.NEXT"
        private const val ACTION_PREV = "com.tecnolegend.tecnomusic.widget.PREV"
        private const val COVER_PX = 192

        fun refresh(ctx: Context, np: NowPlaying?) {
            val manager = AppWidgetManager.getInstance(ctx) ?: return
            val me = ComponentName(ctx, PlayerWidget::class.java)
            if (manager.getAppWidgetIds(me).isEmpty()) return
            manager.updateAppWidget(me, views(ctx, np))
        }

        private fun views(ctx: Context, np: NowPlaying?): RemoteViews {
            val v = RemoteViews(ctx.packageName, R.layout.tm_widget)
            val open = PendingIntent.getActivity(
                ctx, 20, TecnoBridge.openApp(ctx),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            v.setOnClickPendingIntent(R.id.tm_widget_root, open)
            v.setTextViewText(R.id.tm_widget_title, np?.title ?: ctx.getString(R.string.app_name))
            v.setTextViewText(R.id.tm_widget_artist, np?.artist ?: ctx.getString(R.string.tm_widget_idle))
            val cover = np?.let { cover(it.artPath) }
            if (cover != null) {
                v.setImageViewBitmap(R.id.tm_widget_art, cover)
            } else {
                v.setImageViewResource(R.id.tm_widget_art, R.drawable.tm_art_fallback)
            }
            val controls = if (np != null) View.VISIBLE else View.GONE
            for (id in intArrayOf(R.id.tm_widget_prev, R.id.tm_widget_toggle, R.id.tm_widget_next)) {
                v.setViewVisibility(id, controls)
            }
            val playing = np?.playing == true
            v.setImageViewResource(R.id.tm_widget_toggle, if (playing) R.drawable.ic_tm_pause else R.drawable.ic_tm_play)
            v.setContentDescription(
                R.id.tm_widget_toggle,
                ctx.getString(if (playing) R.string.tm_pause else R.string.tm_play),
            )
            v.setOnClickPendingIntent(R.id.tm_widget_prev, button(ctx, ACTION_PREV, 21))
            v.setOnClickPendingIntent(R.id.tm_widget_toggle, button(ctx, ACTION_TOGGLE, 22))
            v.setOnClickPendingIntent(R.id.tm_widget_next, button(ctx, ACTION_NEXT, 23))
            return v
        }

        private fun button(ctx: Context, action: String, code: Int): PendingIntent =
            PendingIntent.getBroadcast(
                ctx, code, Intent(ctx, PlayerWidget::class.java).setAction(action),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )

        /** The cover as a small rounded square. */
        private fun cover(path: String): Bitmap? = runCatching {
            if (path.isEmpty()) return null
            val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(path, opts)
            var sample = 1
            while (minOf(opts.outWidth, opts.outHeight) / (sample * 2) >= COVER_PX) sample *= 2
            val src = BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample })
                ?: return null
            val scale = COVER_PX.toFloat() / minOf(src.width, src.height)
            val shader = BitmapShader(src, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
            shader.setLocalMatrix(
                Matrix().apply {
                    setScale(scale, scale)
                    postTranslate((COVER_PX - src.width * scale) / 2, (COVER_PX - src.height * scale) / 2)
                },
            )
            val out = Bitmap.createBitmap(COVER_PX, COVER_PX, Bitmap.Config.ARGB_8888)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply { this.shader = shader }
            Canvas(out).drawRoundRect(0f, 0f, COVER_PX.toFloat(), COVER_PX.toFloat(), 42f, 42f, paint)
            out
        }.getOrNull()
    }
}
