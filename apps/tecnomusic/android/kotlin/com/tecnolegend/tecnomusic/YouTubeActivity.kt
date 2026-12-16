package com.tecnolegend.tecnomusic

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.view.WindowManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient

/**
 * Plays YouTube Music search results in the official, visible YouTube player.
 * It has its own WebView so the page can identify the app to YouTube (the
 * HTTP Referer). Playback pauses whenever this screen is not visible.
 */
class YouTubeActivity : Activity() {
    private lateinit var web: WebView

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        web = WebView(this)
        web.fitsSystemWindows = true
        web.setBackgroundColor(Color.BLACK)
        web.settings.javaScriptEnabled = true
        web.settings.mediaPlaybackRequiresUserGesture = false
        web.webViewClient = object : WebViewClient() {
            // Links inside the player (logo, title) are not followed.
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                request.isForMainFrame
        }
        setContentView(web)

        // "<" is escaped so a title can't close the script tag.
        val videos = (intent.getStringExtra(VIDEOS) ?: "[]").replace("<", "\\u003c")
        val index = intent.getIntExtra(INDEX, 0)
        val page = PAGE.replace("__INDEX__", index.toString()).replace("__VIDEOS__", videos)
        web.loadDataWithBaseURL("https://$packageName", page, "text/html", "utf-8", null)
    }

    override fun onStop() {
        web.evaluateJavascript("if (window.pause) pause();", null)
        web.onPause()
        super.onStop()
    }

    override fun onStart() {
        super.onStart()
        web.onResume()
    }

    override fun onDestroy() {
        web.destroy()
        super.onDestroy()
    }

    companion object {
        const val VIDEOS = "videos"
        const val INDEX = "index"

        private val PAGE = """<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>
body{margin:0;font-family:sans-serif;color:#fff;background:linear-gradient(160deg,#3a0008,#050505) fixed;min-height:100vh}
#player{display:block;width:100%;aspect-ratio:16/9;min-height:200px}
h3,p{margin:14px 16px}
.bar{display:flex;gap:10px;padding:0 16px 8px}
button{font-size:15px;padding:12px;border-radius:12px;border:1px solid #ff263955;background:#ffffff14;color:#fff}
.bar button{flex:1}
#list button{display:block;width:calc(100% - 32px);margin:0 16px 8px;text-align:left}
#list button.on{background:#c20f18}
</style>
<div id="player"></div>
<h3 id="title"></h3>
<p id="msg"></p>
<div class="bar"><button onclick="play(current-1)">Previous</button><button onclick="play(current+1)">Next</button></div>
<div id="list"></div>
<script>
const videos = __VIDEOS__;
let current = __INDEX__, player, ready = false;
const buttons = videos.map((v, i) => {
  const b = document.createElement("button");
  b.textContent = v.title;
  b.onclick = () => play(i);
  document.getElementById("list").appendChild(b);
  return b;
});
function show() {
  document.getElementById("title").textContent = videos[current] ? videos[current].title : "";
  document.getElementById("msg").textContent = "";
  buttons.forEach((b, i) => b.className = i === current ? "on" : "");
}
function play(i) {
  if (!ready || !videos[i]) return;
  current = i;
  show();
  player.loadVideoById(videos[i].id);
}
function pause() { if (ready) player.pauseVideo(); }
function onYouTubeIframeAPIReady() {
  player = new YT.Player("player", {
    width: "100%",
    playerVars: { playsinline: 1 },
    events: {
      onReady: () => { ready = true; play(current); },
      onStateChange: e => { if (e.data === YT.PlayerState.ENDED) play(current + 1); },
      onError: e => document.getElementById("msg").textContent =
        "This song can't be played here (error " + e.data + "). Try another."
    }
  });
}
show();
</script>
<script src="https://www.youtube.com/iframe_api"></script>
"""
    }
}
