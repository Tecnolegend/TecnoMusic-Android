# TecnoMusic (Android + shared engine): progress

## Status: Android v0.1.0 (M1–M6)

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
  not run on a phone yet. Please install `TecnoMusic-0.1.0-arm64-v8a.apk` and report anything
  odd (notification, lock screen controls, island overlay, back gesture).
- The container's network blocks Audius content nodes and archive.org download servers, so
  online playback was verified against a local server; on a phone it uses the real hosts.
- Jamendo stays hidden until a client ID is set (`.env` at build time, or Settings).
- **64-bit only** (arm64-v8a, x86_64): Dioxus 0.7.10 refuses to build for 32-bit Android
  (`manganis`: "Only 64-bit Android targets are supported"). Android 11+ phones that can
  only run 32-bit apps are rare low-end devices.
- compile/target SDK 36: dx 0.7.10's Gradle template (AGP 8.7) does not know API 37 yet.
- `image` is built with Dioxus's default codec features (pulled in by `dioxus-desktop`).

### Next

1. Device run on a phone; fix what it finds.
2. Windows app (W1–W3) on the shared crates, pinned to the `core-v0.1.0` tag.
