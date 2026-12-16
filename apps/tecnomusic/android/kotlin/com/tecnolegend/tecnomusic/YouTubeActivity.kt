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
        val logo = intent.getStringExtra(LOGO) ?: ""
        val page = PAGE.replace("__LOGO__", logo)
            .replace("__INDEX__", index.toString())
            .replace("__VIDEOS__", videos)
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
        const val LOGO = "logo"

        private val PAGE = """<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>
*{box-sizing:border-box}
body{margin:0;font-family:Inter,Roboto,sans-serif;color:#fff;background:#07060a;min-height:100vh}
#wash{position:fixed;inset:-20%;z-index:-1;background:#3a0008 center/cover;filter:blur(60px) saturate(1.6) brightness(.45)}
header{display:flex;justify-content:center;padding:18px 0 22px}
header svg{height:24px;width:auto}
#player{display:block;width:100%;aspect-ratio:16/9;min-height:200px;background:#000}
main{padding:0 24px 24px}
h4{margin:22px 0 4px;font-size:22px;font-weight:800;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#artist,#msg{margin:0;color:#ffffffa6;font-size:15px}
#seek{width:100%;margin:22px 0 2px;accent-color:#fff}
.times{display:flex;justify-content:space-between;font-size:12px;color:#ffffff80}
.ctrls{display:flex;justify-content:center;align-items:center;gap:36px;margin:14px 0 26px}
button{border:0;background:none;color:#fff;padding:0;font:inherit;cursor:pointer}
.ctrls svg{width:34px;height:34px;fill:currentColor}
#toggle{width:66px;height:66px;border-radius:50%;background:#fff;color:#07060a;display:flex;align-items:center;justify-content:center}
#list button{display:flex;align-items:center;gap:12px;width:100%;height:60px;text-align:left}
#list img,#list i{width:48px;height:48px;border-radius:8px;object-fit:cover;background:#3a0008;flex:none}
#list div{min-width:0}
#list b,#list small{display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#list b{font-size:15px;font-weight:500}
#list small{font-size:13px;color:#ffffff80}
#list .on b{color:#ff3b45;font-weight:700}
</style>
<div id="wash"></div>
<header>__LOGO__</header>
<div id="player"></div>
<main>
<h4 id="title"></h4>
<p id="artist"></p>
<p id="msg"></p>
<input id="seek" type="range" min="0" max="1000" value="0" aria-label="Seek">
<div class="times"><span id="pos">0:00</span><span id="dur">0:00</span></div>
<div class="ctrls">
<button aria-label="Previous" onclick="play(current-1)"><svg viewBox="0 0 24 24"><path d="M6 5h2v14H6zM20 5v14L9 12z"/></svg></button>
<button id="toggle" aria-label="Play or pause" onclick="toggle()"><svg viewBox="0 0 24 24"><path id="glyph" d="M8 5v14l11-7z"/></svg></button>
<button aria-label="Next" onclick="play(current+1)"><svg viewBox="0 0 24 24"><path d="M16 5h2v14h-2zM4 5v14l11-7z"/></svg></button>
</div>
<div id="list"></div>
</main>
<script>
const videos = __VIDEOS__;
const el = id => document.getElementById(id);
let current = __INDEX__, player, ready = false, seeking = false;
const rows = videos.map((v, i) => {
  const row = document.createElement("button");
  const art = document.createElement(v.art ? "img" : "i");
  if (v.art) { art.src = v.art; art.alt = ""; }
  const meta = document.createElement("div"), name = document.createElement("b"), by = document.createElement("small");
  name.textContent = v.title;
  by.textContent = v.detail;
  meta.append(name, by);
  row.append(art, meta);
  row.onclick = () => play(i);
  el("list").appendChild(row);
  return row;
});
function show() {
  const v = videos[current] || {};
  el("title").textContent = v.title || "";
  el("artist").textContent = v.detail || "";
  el("msg").textContent = "";
  el("wash").style.backgroundImage = v.art ? "url(" + JSON.stringify(v.art) + ")" : "";
  rows.forEach((r, i) => r.className = i === current ? "on" : "");
}
function play(i) {
  if (!ready || !videos[i]) return;
  current = i;
  show();
  player.loadVideoById(videos[i].id);
}
function pause() { if (ready) player.pauseVideo(); }
function toggle() {
  if (!ready) return;
  if (player.getPlayerState() === YT.PlayerState.PLAYING) player.pauseVideo(); else player.playVideo();
}
const time = s => Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0");
function tick() {
  if (!ready) return;
  const length = player.getDuration() || 0, at = player.getCurrentTime() || 0;
  if (!seeking) el("seek").value = length ? at / length * 1000 : 0;
  el("pos").textContent = time(at);
  el("dur").textContent = time(length);
}
el("seek").oninput = () => seeking = true;
el("seek").onchange = () => {
  if (ready) player.seekTo(el("seek").value / 1000 * player.getDuration(), true);
  seeking = false;
};
function onYouTubeIframeAPIReady() {
  player = new YT.Player("player", {
    width: "100%",
    playerVars: { playsinline: 1, controls: 0, rel: 0, iv_load_policy: 3, fs: 0 },
    events: {
      onReady: () => { ready = true; play(current); setInterval(tick, 500); },
      onStateChange: e => {
        el("glyph").setAttribute("d", e.data === YT.PlayerState.PLAYING ? "M7 5h4v14H7zM13 5h4v14h-4z" : "M8 5v14l11-7z");
        if (e.data === YT.PlayerState.ENDED) play(current + 1);
      },
      onError: e => el("msg").textContent = "This song can't be played here (error " + e.data + "). Try another."
    }
  });
}
show();
</script>
<script src="https://www.youtube.com/iframe_api"></script>
"""
    }
}
