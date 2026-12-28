# TecnoMusic: progress

## Status: Android v0.7.1 (not released yet)

### v0.7.1

- Show on Discord works on a phone. Fixed its name ("Listening to Game") and missing icon: the name is
  sent with each song, and the icon is a public link instead of a developer-portal asset.
- Download times such as "1798037666914" are removed from the end of song names, also for songs already
  in the library.
- A long title repeated in the artist or album is shown once on Discord.

### v0.7.0: Show on Discord (not released yet)

- New setting **Show on Discord**, off by default: the profile shows "Listening to TecnoMusic" with the
  song, artist, cover and time. Uses Discord's official Social SDK and the Discord app on the phone,
  with no Discord sign-in.
- The setting only appears in builds that include the SDK and an application ID.
- Built with Discord's Social SDK 1.11. Its sign-in screen, voice service, microphone and Bluetooth
  permissions and 32-bit libraries are left out.

### v0.6.1: first public release

Fixes in the engine:
- **Streams start on a helper thread.** A slow server no longer freezes the controls or the song that
  is still playing. The next stream is opened ahead the same way.
- **A dropped connection resumes** where it stopped, for streams and downloads, instead of ending the
  song early. A connection that goes quiet gives up after 30 seconds instead of loading forever.
- **Seeking in a stream** reuses what has arrived instead of downloading the song again.
- **Losing the audio device** (Bluetooth, USB) moves playback to the new one instead of going silent.
- Failed downloads leave no partial file behind, are checked for completeness, and can be tried again.
- A server claiming a huge file size can no longer exhaust the phone's memory.
- Reopening the app with a stream in the queue uses no data until you press play, and returns to the
  same place in the song.
- Playing a list offline starts with the next song that can play, not the first in the list.
- After several unplayable songs in a row, the next song you choose starts normally.

Fixes in the app:
- **Synced lyrics follow the song.** The current line was never highlighted.
- Pause works while a stream is loading.
- Lyrics that couldn't be fetched because of a bad connection are looked for again.
- Clear cache now removes saved lyrics and unused covers, and keeps covers in use.
- A swipe interrupted by a system gesture no longer leaves the player or a row half-moved.
- Listening for more than three hours with the screen off keeps the phone awake enough to go on.
- Quick picks on a new library are no longer all by one artist.
- The welcome screen is no longer covered by a scan message.

Changes:
- **Downloads follow the artist's choice.** The Download button only appears for songs whose artist
  allows it, now that the app is public.
- New setting **Find covers and lyrics**, to stop looking songs up in open databases.
- Website, privacy, security and how-it-works pages, contribution guide, plain MIT licence.

The Android changes (audio device, wake lock) are compiled and packaged but were not run on a phone.

### v0.6.0: the app listens to your songs, new design, much less memory

Every on-device song is measured once in the background (tempo, energy, loudness, silence at both
ends, a 160-point waveform; `analysis.rs`, no network). The current song goes first and the worker
rests half of the time. These build on it:
- **Flow** (top of Home): drag along the wave from Calm to Intense and press Play; the queue starts
  at that energy and moves smoothly from song to song.
- **Sound map**: every measured song as a dot, slow to fast and calm to intense. Tap one to start
  there, or draw a line to queue the songs it crosses.
- **Waveform seek bar**; streams draw theirs while they are heard.
- **Smooth** in the queue reorders what is coming by tempo and energy.
- **Smart lists**: On repeat, Calm, Intense, Running, Newest, Unplayed, Forgotten.
- **Even volume** and **Skip silence** (Settings, Playback; off by default).

Also new: **Repeat a part**, **Bookmarks** on moments of a song, **Sing along** (turns down
centred vocals), **Edit names** (library only, files are not changed), A-Z strip on long lists,
listening streak and hours of the day in stats, **home-screen widget** (Android).

Design: true black, red only for what plays or can be pressed, one variable typeface (Archivo, wide
for names) instead of five Inter files (570 KB to 176 KB), full-bleed cover in the player, one
stylesheet written from scratch instead of layered overrides (`theme.css` tokens, `app.css`).

Performance, measured on the Linux desktop build with software rendering and 160 songs (not a
phone; PSS of app + WebView):

| | 0.5.0 | 0.6.0 |
|---|---|---|
| Home, idle | 566 MB | 453 MB |
| Library after scrolling | 981 MB | 539 MB |
| Playing, in the library | 1033 MB, 166 % CPU | 476-557 MB, 90 % CPU |

- Rows and cards load covers at the size they are shown (144 / 360 px, made once, cached).
- A closed player ignores the clock; progress lines move only when a pixel would change; the
  visualizer and frame meter loops stop when there is nothing to show; polling slows to 1 s when
  the app is not visible.
- Library tabs load only when opened; the queue is shared instead of copied.
- Android: the cover and notification are no longer resent every 5 s, only when they change.
- First run after installing measures the library, which uses about half a CPU core until done
  (roughly 40 ms per one-minute song on the build machine).

Not verified on a phone: the widget and the notification change are compiled, not run (there is no
emulator in the build environment).

### v0.5.0: smooth, natural motion and new features

Performance (the "choppy" fixes):
- The whole UI no longer re-renders on every 150 ms status tick. Playback position lives in its own
  signal read only by the seek bar, lyrics and car bar; track id, playing and has-track are memos.
- Scrolling stays in the page: the header class and the virtual-list position are driven from a
  rAF-throttled JS listener (position sent to Rust at most every 30 px, only on virtual lists).
- Lighter paint: no glass noise layer, 18 px blur, no blur on tiles, ambient background is plain
  gradients (no 60 px filter blur and no endless animation), `content-visibility` on rows.
- Hue changes glide via `@property --a/--b`; easing is expo-out with a tiny spring, no wobble.
- Android asks for the highest refresh-rate mode (90/120 Hz) at the current resolution.

Natural motion:
- Bottom sheets drag down from their top edge and dismiss with the finger (scrim fades with it).
- Swipe the cover left/right to skip: it follows the finger, flies out, the next one slides in.
- Swipe a song row right to add it to the queue (haptic tick at the threshold).

Features:
- Audio-reactive visualizer under the cover (16-band FFT in the engine, canvas bars, bass glow on
  the cover). Toggle in Settings; analysis only runs while the player is open and playing.
- Shake to skip (Android, optional): shake twice for the next song.
- Library "Folders" view groups on-device songs by folder.
- "Save" the current queue as a playlist.

### v0.4.0: fixes from the phone, red and black, whole-phone scan

Bugs fixed:
- **Category tiles felt dead.** Genre, mood and Live radio tiles now open instantly with a
  loading state (skeleton rows, retry on failure) instead of waiting on the network first.
- **"Couldn't play" songs.** Opus (WhatsApp voice, downloader apps), ALAC and WebM/MKV audio now
  decode (libopus is bundled; Symphonia ALAC and MKV demuxers enabled). Streams that fail to
  open are retried up to three times before the song is skipped.
- **Duplicate songs.** Copies of one song in several folders (same title, length within 4 s)
  are hidden, keeping the biggest file; a different length is kept as another version.
- **Unstyled flash on start.** A black splash with the pulsing mark is injected before the first
  paint and fades out once the stylesheet and fonts are ready.

Changes:
- Red and black everywhere. The UI takes the playing song's cover colour only when that colour
  is clearly not red; greys and reds keep the brand look (`tint.rs`, `theme_hues`).
- Header without a panel: mark + wordmark on a fade, glass only after scrolling.
- Smoother player: one transform-only sheet (no overshoot, no live blur animation), staged
  content, drag-down-to-close and swipe-up-to-open that follow the finger.
- New motion: page slides, shelf cascades, nav indicator, heart pop, spring touch feedback.
- Settings rebuilt: summary card, Sound / Library / Display / About. Accent picker, in-app
  island and volume slider removed. The in-app Dynamic Island is gone (the optional pill over
  other apps stays as "Floating player").
- Scans the whole phone (internal storage + SD cards), skipping app data, camera, screenshot and
  recording folders.
- **Download all** on any playlist, mix, favourites, album or list; any streamed song could be
  saved (changed in 0.6.1: only where the artist allows it). Live radio can't.
- New: **8D audio** and **Bass boost** (also as presets), **Moods** (Chill, Focus, Workout,
  Party, Late night, Sad, Sleep, Gaming) on Home and Search, **Car mode** (huge controls).
- Not added: YouTube Music / ytmusicapi (unofficial API and stream extraction).

### v0.3.0: live radio, inside the app

- **Live radio** plays right in the app: search shows a "Live radio" section next to songs,
  and Search > Browse all > Live radio lists popular stations. Stations come from the open
  Radio Browser directory (mirrors `de1` and `all`), keeping only MP3/AAC/OGG/FLAC streams
  that passed their last check (HLS playlists are skipped).
- Streams use a new `LiveSource` (bounded 256 KB buffer, backpressure, no length, no seek);
  the player shows a pulsing **LIVE** badge instead of the scrubber, and hides Download and
  Start radio for stations. Stations are never preloaded as the "next" track.
- Playing a station sends the directory's click count (their popularity ranking).
- Stations stay out of mixes, top artists and song-radio; the taste engine adds a
  "Live radio for you" shelf on Home from your top styles.
- Test: a local server streams a WAV with a `radio:` id through `TrackSource` (no duration,
  no seeking, decodes to the end).


### v0.2.0: personal feed, smarter library, Spotify-class UI

Fixes from the first phone run (realme), and new features:

- **Library reads files properly.** Tags via lofty, with Symphonia as a fallback for files
  lofty can't read (fragmented M4A from downloaders), so durations are no longer `0:00`.
  Untagged files are named from their file names (downloader junk such as site names,
  "(Official Video)" and bitrates is stripped). Schema v2 rescans every local file once.
- **Sound-effect detector.** Files under 30 s, voice notes, clips in game/ringtone/SFX
  folders and "sound pack" folders (mostly very short files) are marked as clips and hidden
  everywhere (Settings > Show short clips brings them back). Notification, ringtone and
  `.nomedia` folders are skipped.
- **Artwork and names from open databases.** A background worker matches untagged songs and
  songs without covers against MusicBrainz (1 request/s, backoff on 503) and fetches the
  cover from the Cover Art Archive; tagged files keep their names. Lyrics fall back to
  LRCLIB (cached, keyed by artist + title).
- **The logo instead of blank art.** Songs without a cover show the TecnoMusic mark in the
  app, the notification, the lock screen and the system media pill / overlay island.
  Streamed songs' covers are cached for the system controls.
- **No provider names in the app** (credits only in song info and Licences and credits).
  **No API keys in the app UI**: keys are baked in at build time from the git-ignored `.env`
  or CI secrets, XOR-masked in the binary (obfuscation, not secrecy).
- **No Online/Offline switch.** The app follows the phone's connection
  (`ConnectivityManager` → `net:0|1`).
- **Search** ranks results (exact title > prefix > words, artist bonus, popularity, junk and
  snippets demoted, duplicates removed), shows a Top result, your library, then songs. The
  search box no longer drops letters when typing fast.
- **Taste engine** (`taste.rs`, on-device): plays, completions, skips, likes and "Not
  interested" are recorded and decay with a 30-day half-life. Home is a personal feed:
  quick picks, daily mixes per favourite style or artist (artists spread out, reshuffled
  daily), "Recommended for you" and "More <style>" rows from the catalogues, on repeat,
  rediscover, top artists, recently added. Day one works from the library's contents.
- **Song radio**: start a radio from any song; similar songs from your library and the
  catalogues, topped up automatically.
- **Sound effects**: Slowed + Reverb, Nightcore, Sped up, Concert hall, Vaporwave, or any
  speed 70–135 % and reverb mix (speed by resampling, Freeverb-style reverb).
- **Sleep timer** (5–90 min or end of song) with a 20 s fade-out.
- **Your listening**: minutes, plays, top artists and your sound for 7 days / 30 days / all
  time.
- **UI**: three tabs (Home, Search, Your Library); Library filter chips (Playlists, Albums,
  Artists, Downloaded, On this device) with Liked Songs and Downloads pinned; white search
  pill; denser rows; mix covers; top bar that frosts only when content scrolls under it;
  shorter copy everywhere.
- 52 tests (core 47, UI 5); clippy `-D warnings` clean on host, desktop and Android.

## v0.1.0 (M1–M6)

| Milestone | State |
|---|---|
| M0 Spike, design, brand | done |
| M1 Engine + library + CLI | done |
| M2 Android shell (service, session, notification) | done (needs a device run) |
| M3 UI: all screens, Crimson Glass | done |
| M4 Online: Jamendo, Audius, Internet Archive | done (Jamendo needs a client ID) |
| M5 Downloads, Offline mode, Dynamic Island | done |
| M6 Signed APKs, release | done (v0.1.0) |

### Engine (`tecno-core`)

- **Playback.** Symphonia decode → optional rubato resample → lock-free `rtrb` ring →
  cpal callback (no allocation, lock or I/O in the callback; ~8 ms gain ramps; silence on
  underrun). The next track opens 20 s early and is handed over inside one chunk:
  **gapless**. Equal-power crossfade, 10-band EQ with 7 presets, seek, shuffle, repeat
  (off/all/one), output suspends after 30 s paused, unplayable tracks are skipped.
- **Library.** SQLite (WAL) with FTS5 search, favourites, playlists, play history,
  incremental folder scanner (lofty tags, embedded art → 512 px thumbnails, .lrc and
  embedded lyrics).
- **Online.** One network gate (`Net`): Offline mode refuses every request at that gate.
  Jamendo (needs a client ID), Audius, Internet Archive (CC and public-domain only).
  Streaming is progressive into memory. A **download is offered only when the provider
  allows it** (Jamendo `audiodownload_allowed`, Audius `is_downloadable` without conditions,
  Archive CC/PD). Downloads keep the artist, licence and artwork.
- 37 tests, including an end-to-end gapless hand-over through the engine and HTTP
  streaming + resampling against a local server.

### UI (`tecno-ui`, Dioxus 0.7)

Home (provider shelves, moods, your downloads, on this device, on repeat), Search (instant
local FTS + debounced online), Library (songs/albums/artists/playlists, favourites,
virtualised lists), Downloaded (storage meter, jobs), album/artist/playlist pages, full
player, queue, synced lyrics, track menu, equalizer, settings, onboarding, in-app Dynamic
Island. **Crimson Glass**: frosted panels (`backdrop-filter` blur + saturation, light rim,
inner glow) over an ambient background tinted from the current artwork. Reduce effects is
a setting; the frame meter also switches it on **for the session** if frames drop for 5 s
(never saved, never during a library scan).

### Android shell (`apps/tecnomusic/android`, assembled by `cargo xtask android`)

- `MainActivity` (replaces dx's stub): passes app paths and permission state to Rust before
  Rust starts; edge-to-edge with real insets exposed to CSS; system back closes the app's
  own layers first; runtime permissions (READ_MEDIA_AUDIO + POST_NOTIFICATIONS on 13+,
  storage below).
- `PlaybackService`: foreground `mediaPlayback` service, framework `MediaSession`
  (lock screen, headset, Bluetooth), MediaStyle notification, audio focus (pause on loss,
  resume after transient loss), pause when headphones are unplugged, wake lock only while
  playing, stops itself after 10 min paused.
- `IslandOverlay`: the island over other apps. **Off by default**; needs the setting and the
  overlay permission; shown only while TecnoMusic is in the background. Tap opens the app,
  swipe skips, drag moves it.
- Manifest: `extractNativeLibs=false` (libraries load straight from the APK), HTTPS only,
  no backups.

### Build and release

`cargo xtask android` builds `libmain.so` for arm64-v8a and x86_64, overlays the
shell, runs Gradle (R8 + resource shrinking), then **checks 16 KB alignment** (ELF LOAD
segments and `zipalign -c -P 16`) and **signatures** (`apksigner verify`) before copying
per-ABI and universal APKs to `dist/`.

### Measured

| What | Result |
|---|---|
| APK size (signed release, R8) | arm64-v8a **11.9 MB**, x86_64 13.3 MB, universal 23.6 MB |
| `libmain.so` (fat LTO, stripped) | arm64 10.3 MB, x86_64 11.7 MB; stored uncompressed |
| 16 KB page size | all 64-bit `libmain.so` LOAD segments 16384; `zipalign -c -P 16` passes |
| Tests | core 37 passed, UI 5 passed; clippy `-D warnings` clean (host, Android, desktop) |
| Live providers (CLI, from this container) | Audius trending/search 10 results; Archive 10 CC results; offline-check refuses all three |

### Known issues / limits

- **No device or emulator here** (no KVM), so the Android shell is compiled and packaged but
  not run on a phone yet. Please report anything
  odd (notification, lock screen controls, island overlay, back gesture).
- The container's network blocks Audius content nodes and archive.org download servers, so
  online playback was verified against a local server; on a phone it uses the real hosts.
- Jamendo stays hidden in builds without a client ID (`.env` at build time).
- **64-bit only** (arm64-v8a, x86_64): Dioxus 0.7.10 refuses to build for 32-bit Android
  (`manganis`: "Only 64-bit Android targets are supported"). Android 11+ phones that can
  only run 32-bit apps are rare low-end devices.
- compile/target SDK 36: dx 0.7.10's Gradle template (AGP 8.7) does not know API 37 yet.
- `image` is built with Dioxus's default codec features (pulled in by `dioxus-desktop`).

### Next

1. Fix what the first public users find.
2. Windows app on the shared crates.
