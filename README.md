<p align="center"><img src="branding/export/readme-banner.png" alt="TecnoMusic" width="100%"></p>

<p align="center">
  <b>A free, open-source music player for Android.</b><br>
  Plays the songs on your phone, streams free music and live radio, and has no ads, no account and no tracking.
</p>

<p align="center">
  <a href="https://github.com/Tecnolegend/TecnoMusic-Android/releases/latest"><b>Download the APK</b></a> ·
  <a href="https://tecnolegend.github.io/TecnoMusic-Android/">Website</a> ·
  <a href="docs/HOW-IT-WORKS.md">How it works</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="SECURITY.md">Security</a>
</p>

<p align="center">
  <a href="https://github.com/Tecnolegend/TecnoMusic-Android/actions/workflows/ci.yml"><img src="https://github.com/Tecnolegend/TecnoMusic-Android/actions/workflows/ci.yml/badge.svg" alt="Build status"></a>
  <a href="https://github.com/Tecnolegend/TecnoMusic-Android/releases/latest"><img src="https://img.shields.io/github/v/release/Tecnolegend/TecnoMusic-Android?color=E5171F" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-E5171F" alt="MIT licence"></a>
  <img src="https://img.shields.io/badge/Android-11%2B-E5171F" alt="Android 11 or newer">
</p>

<p align="center"><img src="docs/assets/hero.webp" alt="TecnoMusic's library, home screen, player, sound map and lyrics" width="100%"></p>

## What makes it different

**Flow.** Slide from calm to intense and press Play. TecnoMusic plays your own songs at that energy, each
one leading into the next.

**Sound map.** Every song you own as a dot, placed by tempo and energy. Tap one to start there, or draw a
line and play whatever it crosses.

**Seek by waveform.** See the quiet parts and the drops before you get to them. Bookmark a moment, or
repeat just one part of a song.

| Player | Takes the cover's colour | Sound effects | Queue | Your listening |
|---|---|---|---|---|
| ![Player with a waveform seek bar](docs/assets/screens/player.webp) | ![The player in blue, matching a blue cover](docs/assets/screens/player-blue.webp) | ![Slowed and reverb, Nightcore, 8D and more](docs/assets/screens/effects.webp) | ![The queue](docs/assets/screens/queue.webp) | ![Minutes listened, listening hours and top artists](docs/assets/screens/stats.webp) |

<sub>Real screenshots of version 0.6.1 from its desktop development build, which has the same interface as
the phone app. The songs, covers and listening history are demo data.</sub>

## Everything else

- **Your files:** MP3, FLAC, Ogg Vorbis, Opus, M4A/AAC and WAV, found automatically across the phone and
  SD cards. Voice notes, sound effects and duplicate copies stay out of the way.
- **Free music:** songs from Jamendo, Audius and the Internet Archive, played in full. Download the ones whose
  artists allow it.
- **Live radio** from thousands of stations.
- **Sound:** gapless playback, crossfade, 10-band equalizer, even volume, skip silence, Slowed + Reverb,
  Nightcore, 8D, bass boost.
- **Lyrics** in time with the music, and *Sing along* to turn the vocals down.
- **For you:** daily mixes, song radio and smart playlists, worked out on your phone.
- **Everyday:** lock-screen controls, home-screen widget, car mode, sleep timer, floating player.

## Install

1. On your phone, open the [latest release](https://github.com/Tecnolegend/TecnoMusic-Android/releases/latest).
2. Download **`TecnoMusic-…-arm64-v8a.apk`**. If it won't install, use the `universal` one.
3. Open the file. Android may ask you to allow installs from your browser; you can turn that off again
   afterwards.

You need Android 11 or newer on a 64-bit phone. Updates install over the old version and keep your library.
[How to check that your download is genuine.](SECURITY.md#checking-your-download)

## Privacy in short

Your library, history and recommendations stay on your phone. The app has no server, analytics or
advertising. It does connect to the music catalogues you stream from, and it looks up missing covers and
lyrics by song name, which you can turn off. [PRIVACY.md](PRIVACY.md) lists every service and what it
receives.

## Good to know

- TecnoMusic is young. It is tested on a computer by automated tests, and the Android build has had only
  limited testing on real phones. Please [report what breaks](https://github.com/Tecnolegend/TecnoMusic-Android/issues/new/choose).
- It has no Spotify or YouTube catalogue. It plays your files and music its artists chose to make free.

## Build it yourself

You need Rust 1.97 (set by `rust-toolchain.toml`), JDK 17 or newer, the Android SDK with platform 36 and
build-tools 37, NDK r28 or newer, and `cargo binstall dioxus-cli@0.7.10`.

```sh
export ANDROID_HOME=~/Android/Sdk ANDROID_NDK_HOME=$ANDROID_HOME/ndk/<version>
cargo xtask android            # APKs in dist/; add --debug or --abi arm64-v8a
```

On Linux, tests also need `libasound2-dev`, and the desktop build needs WebKitGTK.

```sh
cargo test -p tecno-core
dx serve -p tecnomusic --platform desktop --features desktop
```

**Keys and signing.** Audius, the Internet Archive and radio work without a key. For Jamendo, get a free
client ID from [devportal.jamendo.com](https://devportal.jamendo.com) and put
`TECNO_JAMENDO_CLIENT_ID=…` in a file named `.env`. To sign, point `TECNO_SIGNING_PROPERTIES` at a file with
`storeFile`, `storePassword`, `keyAlias` and `keyPassword`. Keep both out of git; `.env` is already ignored.

**Show on Discord** is left out unless you add it. Create an application in Discord's
[developer portal](https://discord.com/developers/applications), upload an art asset named `logo`, set
`TECNO_DISCORD_APP_ID=…` in `.env`, and put `discord_partner_sdk.aar` (Social SDK 1.10 or newer) in
`vendor/`. Discord's licence doesn't allow the SDK to be shared in this repository.

| Folder | What is in it |
|---|---|
| `crates/tecno-core` | The engine: playback, library, streaming, recommendations |
| `crates/tecno-ui` | The interface |
| `crates/tecno-cli` | The engine from the command line |
| `apps/tecnomusic` | The app and its Android shell |
| `xtask` | Build and brand tooling |
| `docs` | The website and [how it works](docs/HOW-IT-WORKS.md) |

Want to help? Read [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits and licence

Created and maintained by **[Tecnolegend](https://github.com/Tecnolegend)**.

The code is under the [MIT licence](LICENSE). The TecnoMusic name and logo in `branding/` belong to
Tecnolegend and are not part of that licence, so please give a fork its own name and logo. The libraries,
typeface and services it relies on are listed in [THIRD_PARTY.md](THIRD_PARTY.md). Music belongs to its
artists and keeps its own licence, shown in each song's info.
