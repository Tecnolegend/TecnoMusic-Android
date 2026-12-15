<p align="center"><img src="branding/export/readme-banner.png" alt="TecnoMusic: Your music. Online or offline. Faster than anything else." width="100%"></p>

# TecnoMusic (Android + shared engine)

A premium music player written in **Rust**: local library with gapless playback, an Online
mode that streams and downloads **legally licensed** music (Jamendo, Audius, Internet
Archive), an Offline mode that never touches the network, and a Dynamic Island now-playing
pill. Android first (Android 11 → 17), then Windows (`tecnomusic-windows`, which reuses this
repo's `tecno-core` and `tecno-ui`).

> Status: **Milestone 0** (spike, design, brand). See [PROGRESS.md](PROGRESS.md).

## Layout

| Path | What |
|---|---|
| `crates/tecno-core` | Engine: playback, library, providers, settings. Pure Rust, no UI or OS types. |
| `crates/tecno-ui` | Dioxus 0.7 UI and the "Crimson Glass" design system (`assets/theme.css`). |
| `apps/tecnomusic` | The app binary (`dx` builds it for Android; desktop/web for development). |
| `xtask` | Build tooling: `cargo xtask brand`, `cargo xtask design`. |
| `branding/` | Logo sources and every generated icon/asset. See [branding/BRAND.md](branding/BRAND.md). |
| `docs/design/` | Clickable design preview, screenshots, logo options sheet. |
| `tools/` | Logo vectoriser and design screenshot scripts. |

## Build

Requirements: Rust 1.97 (pinned in `rust-toolchain.toml`), JDK 17+, Android SDK with
platform 37 and build-tools 37, **NDK r28 or newer** (r30 used; needed for 16 KB page
alignment), `dioxus-cli` 0.7 (`cargo binstall dioxus-cli@0.7.10`).

```sh
cargo test --workspace                     # engine + UI logic tests
cargo xtask brand                          # regenerate brand assets from SVG sources

export ANDROID_HOME=~/Android/Sdk ANDROID_NDK_HOME=$ANDROID_HOME/ndk/30.0.16248370
cargo xtask android                       # release arm64 APK with our icons/splash -> dist/
dx serve -p tecnomusic --android                                        # run on a device/emulator
```

Design preview: `cargo xtask design`, then open `docs/design/preview/index.html`.

## Screens (design preview)

| Home | Player | Downloaded | Island |
|---|---|---|---|
| ![](docs/design/screen-home.png) | ![](docs/design/screen-player.png) | ![](docs/design/screen-downloads.png) | ![](docs/design/screen-island-expanded.png) |

## Legal

Proprietary, all rights reserved (see [LICENSE](LICENSE)). Third-party components and their
licences: [THIRD_PARTY.md](THIRD_PARTY.md). TecnoMusic only uses providers whose terms allow
streaming and downloading; it does not scrape or rip any DRM- or ToS-protected service.
