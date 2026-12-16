<p align="center"><img src="branding/export/readme-banner.png" alt="TecnoMusic: Your music. Online or offline. Faster than anything else." width="100%"></p>

# TecnoMusic (Android + shared engine)

A premium music player written in **Rust**: your local library with gapless playback, free
and legally licensed music to stream and download from official open-catalogue APIs, a
personal feed, live internet radio and song radio driven by an on-device taste engine, Slowed + Reverb /
Nightcore effects, synced lyrics and a Dynamic Island now-playing pill. Android first
(Android 11 → 17), then Windows (`tecnomusic-windows`, which reuses this repo's
`tecno-core` and `tecno-ui`).

> Status: **Android v0.3.0**. See [PROGRESS.md](PROGRESS.md).

API keys are never committed: put them in `.env` (git-ignored, see below) for local builds
and in GitHub Actions secrets (`TECNO_JAMENDO_CLIENT_ID`, optional `TECNO_AUDIUS_API_KEY`)
for release builds. They are baked into the binary at build time.

## Layout

| Path | What |
|---|---|
| `crates/tecno-core` | Engine: playback, library, providers, downloads, settings. Pure Rust, no UI or OS types. |
| `crates/tecno-cli` | Command-line harness for the engine (`play`, `scan`, `search`, `trending`, `offline-check`). |
| `crates/tecno-ui` | Dioxus 0.7 UI and the "Crimson Glass" design system (`assets/theme.css`). |
| `apps/tecnomusic` | The app binary (`dx` builds it for Android; desktop for development) and the JNI bridge. |
| `apps/tecnomusic/android` | The Android shell: Kotlin activity, media service, island overlay, manifest, Gradle module. |
| `xtask` | Build tooling: `cargo xtask android`, `cargo xtask brand`, `cargo xtask design`. |
| `branding/` | Logo sources and every generated icon/asset. See [branding/BRAND.md](branding/BRAND.md). |
| `docs/design/` | Clickable design preview, screenshots, logo options sheet. |
| `tools/` | Logo vectoriser and design screenshot scripts. |

## Build

Requirements: Rust 1.97 (pinned in `rust-toolchain.toml`), JDK 17+, Android SDK with
platform 36 and build-tools 37, **NDK r28 or newer** (r30 used; 16 KB page alignment),
`dioxus-cli` 0.7.10 (`cargo binstall dioxus-cli@0.7.10`; it must match the `dioxus` crate).

```sh
cargo test -p tecno-core                  # engine tests (needs libasound2-dev on Linux)
cargo run -p tecno-cli -- trending audius # try the providers from a terminal

# Android: per-ABI (arm64-v8a, x86_64) + universal APKs -> dist/
export ANDROID_HOME=~/Android/Sdk ANDROID_NDK_HOME=$ANDROID_HOME/ndk/30.0.16248370
export TECNO_SIGNING_PROPERTIES=~/secure/tecnomusic/signing.properties   # optional
cargo xtask android                       # add --debug for a debug build, --abi arm64-v8a for one ABI
```

**Provider keys** (optional) go in `.env` at the repo root, which is git-ignored, or in the
app's Settings → Online sources:

```sh
TECNO_JAMENDO_CLIENT_ID=...   # free at devportal.jamendo.com; enables Jamendo
TECNO_AUDIUS_API_KEY=...      # optional
```

**Release signing**: `TECNO_SIGNING_PROPERTIES` points at a file outside the repo with
`storeFile`, `storePassword`, `keyAlias` and `keyPassword`. CI signs when the
`ANDROID_KEYSTORE_B64` and `ANDROID_KEYSTORE_PASSWORD` secrets are set. Keystores and
`.env` are never committed.

**Releases**: Actions → *release* → Run workflow (version from `Cargo.toml`) builds signed
APKs, tags `v<version>` and `core-v<version>` and publishes the private GitHub release.

Desktop (development only): `dx serve -p tecnomusic --platform desktop --features desktop`.

## Screens (the real app, desktop dev build)

| Home (personal feed) | Search | Your Library | Player | Sound effects |
|---|---|---|---|---|
| ![](docs/app/home.png) | ![](docs/app/search.png) | ![](docs/app/library.png) | ![](docs/app/player.png) | ![](docs/app/effects.png) |

The original design preview is in `docs/design/` (`cargo xtask design`).

## Legal

Proprietary, all rights reserved (see [LICENSE](LICENSE)). Third-party components and their
licences: [THIRD_PARTY.md](THIRD_PARTY.md). TecnoMusic only uses providers whose terms allow
streaming and downloading; it does not download or rip from any DRM- or
ToS-protected service. YouTube Music search (personal use) uses an unofficial endpoint and
plays only in the official, visible YouTube player: no downloading or background playback.
