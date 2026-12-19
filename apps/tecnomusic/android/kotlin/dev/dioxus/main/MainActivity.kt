package dev.dioxus.main

import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.tecnolegend.tecnomusic.TecnoBridge

typealias BuildConfig = com.tecnolegend.tecnomusic.BuildConfig

/**
 * TecnoMusic's activity (replaces the stub dx generates). Hands the app
 * paths and permission state to Rust before the Rust app starts, routes the
 * system back gesture into the app's own navigation, keeps the WebView
 * edge-to-edge with the real system-bar insets exposed to CSS, and reports
 * permission results back to Rust.
 */
class MainActivity : WryActivity() {
    override val handleBackNavigation: Boolean = false

    private val main = Handler(Looper.getMainLooper())
    private var webView: WebView? = null
    private var insetsJs: String? = null
    private var overlayGranted = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // Before super.onCreate: that is where Rust's main() starts.
        TecnoBridge.attach(this)
        overlayGranted = Settings.canDrawOverlays(this)
        super.onCreate(savedInstanceState)

        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        window.isNavigationBarContrastEnforced = false
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }

        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    val wv = webView
                    if (wv == null) {
                        moveTaskToBack(true)
                        return
                    }
                    // The app closes its own layers (dialog, sheet, player, page);
                    // when nothing is left it asks Rust to send the task to the back.
                    wv.evaluateJavascript(
                        "(typeof window.__tmBack === 'function') ? (window.__tmBack(), 1) : 0",
                    ) { handled -> if (handled != "1") moveTaskToBack(true) }
                }
            },
        )
    }

    override fun onWebViewCreate(webView: WebView) {
        this.webView = webView
        webView.setBackgroundColor(Color.BLACK)
        webView.overScrollMode = WebView.OVER_SCROLL_NEVER
        ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            val d = resources.displayMetrics.density
            insetsJs = "(()=>{const s=document.documentElement.style;" +
                "s.setProperty('--safe-top','${bars.top / d}px');" +
                "s.setProperty('--safe-bottom','${bars.bottom / d}px');" +
                "s.setProperty('--safe-left','${bars.left / d}px');" +
                "s.setProperty('--safe-right','${bars.right / d}px');})()"
            pushInsets()
            insets
        }
        // The page may not exist yet when insets first arrive: repeat while it loads.
        for (delay in longArrayOf(300, 1000, 2500, 5000)) {
            main.postDelayed({ pushInsets() }, delay)
        }
        ViewCompat.requestApplyInsets(webView)
    }

    private fun pushInsets() {
        val js = insetsJs ?: return
        webView?.evaluateJavascript(js, null)
    }

    override fun onStart() {
        super.onStart()
        TecnoBridge.setForeground(true)
    }

    /** Runs the screen at its highest refresh rate (90/120 Hz) at the current resolution. */
    private fun useHighestRefreshRate() {
        try {
            val d = display ?: return
            val cur = d.mode
            val best = d.supportedModes
                .filter { it.physicalWidth == cur.physicalWidth && it.physicalHeight == cur.physicalHeight }
                .maxByOrNull { it.refreshRate } ?: return
            val lp = window.attributes
            if (lp.preferredDisplayModeId != best.modeId) {
                lp.preferredDisplayModeId = best.modeId
                lp.preferredRefreshRate = best.refreshRate
                window.attributes = lp
            }
        } catch (_: Exception) {
            // Keep the system default.
        }
    }

    override fun onResume() {
        super.onResume()
        useHighestRefreshRate()
        pushInsets()
        // Returning from the overlay-permission screen.
        val granted = Settings.canDrawOverlays(this)
        if (granted != overlayGranted) {
            overlayGranted = granted
            TecnoBridge.command(if (granted) "overlay_granted" else "overlay_denied")
        }
    }

    override fun onStop() {
        TecnoBridge.setForeground(false)
        super.onStop()
    }

    fun requestMedia() {
        val perms = TecnoBridge.mediaPermissions()
        if (perms.all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }) {
            TecnoBridge.command("media_granted")
        } else {
            requestPermissions(perms, REQUEST_MEDIA)
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQUEST_MEDIA) {
            TecnoBridge.command(if (TecnoBridge.hasMediaPermission(this)) "media_granted" else "media_denied")
        }
    }

    companion object {
        private const val REQUEST_MEDIA = 41
    }
}
