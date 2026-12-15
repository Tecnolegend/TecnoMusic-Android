# TecnoMusic (Android + shared engine): progress

## Status: Milestone 0 (spike, design, brand): in progress

### Done

- **Environment.** Ubuntu 24.04 cloud container: Rust 1.97.0 (pinned) with Android, Windows
  and wasm targets; Android SDK command-line tools, platform `android-37.0` (Android 17, the
  latest stable API; the brief's "API 36" is one release behind), build-tools 37.0.0,
  **NDK r30** (`30.0.16248370`, 16 KB-aligned by default), platform-tools; JDK 21;
  `dioxus-cli` 0.7.10 (must match the `dioxus` crate version exactly; 0.7.12 refuses
  0.7.10); `cargo-ndk` 4.1.2; potrace, Playwright + Chromium for tooling.
- **Repo.** Cargo workspace (`tecno-core`, `tecno-ui`, `apps/tecnomusic`, `xtask`), release
  profile per the brief plus a `release-small` (`opt-level = "s"`) profile to compare, CI
  workflow (fmt, clippy `-D warnings`, tests, brand-asset drift check, Android APK build,
  16 KB alignment checks), `.claude/settings.json` with attribution off, proprietary
  LICENSE, THIRD_PARTY.md. Commits are authored as Tecnolegend; `git log --format=full`
  confirms no co-author trailers.
- **Brand kit.** The supplied logo is vectorised (`tools/trace-logo.py`, potrace) into SVG
  sources and is the production mark: red mark on a pure-black icon. `cargo xtask brand`
  regenerates every asset: Android adaptive icon (foreground / background / monochrome,
  safe zone enforced by the build), legacy and round mipmaps, notification icon, animated
  splash (AVD), Play Store icon, Windows `.ico` / tray / installer BMPs, favicons, OG image,
  README banner, in-app splash and island loader. The three exploration concepts (T-Wave,
  T-Pulse, T-Orbit) and a white-on-red variant are kept in `branding/alternatives/`.
  Comparison sheet: `docs/design/logo-options.png`. Rules: `branding/BRAND.md`.
- **Design system + preview.** Crimson Glass tokens (`crates/tecno-ui/assets/theme.css`),
  own icon set, clickable HTML preview (`docs/design/preview/`) of Home, Search, Library,
  Downloaded, full player, queue/lyrics sheets, settings, Online/Offline switch and the
  Dynamic Island (compact/expanded, swipe to skip). Screenshots in `docs/design/`.
- **Spike.** `tecno-ui::App`: virtualised 5,000-row list, glass header/mini-player/nav,
  full-screen player with an artwork-colour wash, frame-time meter (median/p95 every second,
  logged as `tm-meter` to logcat) with automatic "Reduce effects", scripted scroll benchmark
  (`tm-bench`). `tecno-core` has the track model and a deterministic demo catalogue.

### Measured

| What | Result | Notes |
|---|---|---|
| Design preview scroll, glass on, 4× CPU throttle (desktop Chromium) | median 16.7 ms, p95 16.8 ms, worst 83–100 ms | proxy only; worst frame is the first frame after a DOM append |
| Same, Reduce effects | median 16.7 ms, p95 16.8 ms, worst 50–67 ms | |
| **Dioxus spike** (wasm build, real UI code), 5,000 rows, glass on, 1× CPU | scroll median 16.7 ms, p95 16.7, max 16.8 | 22 rows in DOM (239 elements), JS heap ~10 MB, first rows at 134 ms |
| Dioxus spike, glass on, **4× CPU** | median 16.7 ms, p95 16.8, max 33.3 | 60 fps held; one 33 ms frame |
| Dioxus spike, Reduce effects, 4× CPU | median 16.7 ms, p95 16.7, max 33.4 | |
| Android APK, arm64, release Rust | **16.2 MB**; `libmain.so` 3.3 MB | rest is unminified AndroidX dex (debug variant until signing in M6; R8 will cut most of it) |
| 16 KB page size | `zipalign -c -P 16` passes; all `libmain.so` LOAD segments 2^14 | NDK r30 |
| Release build time (arm64, cold) | ~3 min Rust + ~1 min Gradle | 4-core container |
| Text contrast on `--bg-0` | 20.4 / 10.4 / 6.5 : 1 | `--text-3` raised from .48 to .56 for margin on glass |

### Decision gate (Dioxus vs Slint): pending a device

The brief asks for frame times and RAM on a mid-range Android phone or emulator. This cloud
container has **no KVM**, so no Android emulator can run here, and no phone is attached.
What exists: the spike APK (`cargo xtask android` → `dist/`) and an in-app meter +
"Run scroll test" button (open the player) that log `tm-meter` / `tm-bench` lines to logcat
(`adb logcat | grep tm-`). The desktop proxy above (real Dioxus code, 4× CPU throttle) holds
60 fps with glass on, so **staying on Dioxus**; the device run confirms or overturns it.

### Known issues

- GitHub: the session's `gh` token is invalid, so `Tecnolegend/tecnomusic-android` and
  `tecnomusic-windows` are not created yet and nothing is pushed. Commits are local.
- `dx` 0.7.10 generates its own Gradle project (AGP 8.7, Kotlin 2.0) with default launcher
  icons and a light theme; `cargo xtask android` overlays our icons, splash, name and dark
  theme and re-runs Gradle. The Kotlin shell (M2) uses the same overlay.
- **compile/target SDK is 36 (Android 16) for now**, not 37: AGP 8.7 cannot resolve Android
  17's `android-37.0` platform. M2 overlays newer Gradle files (AGP that knows API 37) and
  moves to 37. minSdk stays 30.
- The generated manifest has `extractNativeLibs="true"` (still 16 KB-compliant, but bigger
  installs); M2's custom manifest switches it off.
- `dx` downloads esbuild/binaryen with its own TLS stack, which this container's proxy
  rejects; they were pre-installed into `~/.local/share/.dx/tools`. Not an issue on CI or
  a normal machine. CI sets `DX_TELEMETRY_ENABLED=false` (dx's own usage stats).
- Desktop Linux builds need GTK/WebKitGTK dev packages (not needed for Android/Windows).

### Next

1. Device run of the spike → decision gate numbers.
2. M1: engine (symphonia + cpal playback, gapless, seek, EQ, crossfade, SQLite library,
   scanner, tags/artwork, queue, settings) with `tecno-cli` harness.
