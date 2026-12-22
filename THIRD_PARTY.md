# Third-party components

Direct dependencies and bundled assets, with their licences. A full transitive licence
report (`cargo about`) and a `cargo deny` licence gate are planned.

## Shipped in the app

| Component | Version | Licence | Use |
|---|---|---|---|
| [Dioxus](https://github.com/DioxusLabs/dioxus) (+ dioxus-desktop/wry/tao) | 0.7.10 | MIT OR Apache-2.0 | UI framework (WebView renderer) |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | 0.6.1 | MPL-2.0 | Decoding MP3, FLAC, Ogg Vorbis, WAV, AAC/M4A, ALAC, WebM/MKV (unmodified; source at crates.io) |
| [libopus](https://opus-codec.org) via symphonia-adapter-libopus 0.3.0 | 0.3.0 | BSD-3-Clause (libopus), MIT/Apache-2.0 (adapter) | Decoding Opus audio |
| [cpal](https://github.com/RustAudio/cpal) | 0.18.2 | Apache-2.0 | Audio output (AAudio on Android) |
| [rubato](https://github.com/HEnquist/rubato) + audioadapter-buffers | 5.1.1 / 5.2.0 | MIT | Sample-rate conversion |
| [rtrb](https://github.com/mgeier/rtrb) | 0.4.1 | MIT OR Apache-2.0 | Lock-free ring buffer to the audio callback |
| [lofty](https://github.com/Serial-ATA/lofty-rs) | 0.26.0 | MIT OR Apache-2.0 | Tags, artwork, embedded lyrics |
| [rusqlite](https://github.com/rusqlite/rusqlite) + bundled [SQLite](https://sqlite.org) | 0.44.0 / libsqlite3-sys 0.41.0 | MIT / public domain | Library database, FTS5 search |
| [ureq](https://github.com/algesten/ureq) | 3.6.0 | MIT OR Apache-2.0 | HTTPS client (the single network gate) |
| [rustls](https://github.com/rustls/rustls) + [ring](https://github.com/briansmith/ring) | 0.23.49 / 0.17.14 | Apache-2.0 OR ISC OR MIT / Apache-2.0 AND ISC | TLS |
| [webpki-roots](https://github.com/rustls/webpki-roots) | 1.0.12 | CDLA-Permissive-2.0 | Mozilla root certificates |
| [image](https://github.com/image-rs/image) | 0.25.10 | MIT OR Apache-2.0 | Artwork thumbnails (JPEG/PNG) |
| [jni](https://github.com/jni-rs/jni-rs) | 0.21.1 | MIT OR Apache-2.0 | Android bridge |
| [tokio](https://github.com/tokio-rs/tokio) (time, via Dioxus) | 1.54.2 | MIT | UI timers |
| serde / serde_json / thiserror / anyhow | 1.0 | MIT OR Apache-2.0 | Settings, provider JSON, errors |
| crossbeam-channel / parking_lot / futures-channel | 0.5 / 0.12 / 0.3 | MIT OR Apache-2.0 | Threads and channels |
| walkdir | 2.5.1 | Unlicense OR MIT | Folder scanning |
| [tracing](https://github.com/tokio-rs/tracing) (+ tracing-subscriber in the CLI) | 0.1 / 0.3 | MIT | Logging |
| AndroidX appcompat, core, activity, webkit | 1.7.1 / 1.16.0 / 1.10.1 / 1.13.0 | Apache-2.0 | Android shell (Kotlin) |
| [Archivo](https://github.com/Omnibus-Type/Archivo) variable font (Latin, Latin Extended) | 5.3.1 (Fontsource build) | SIL OFL 1.1 (`crates/tecno-ui/assets/Archivo-LICENSE.txt`) | UI typeface, bundled (no network fetch) |

Music from Jamendo, Audius and the Internet Archive is shown with its artist and licence
(in each song's info sheet and on the in-app "Licences and credits" page); downloads are
offered only where the provider marks a track downloadable.

### Online services (official, documented, free APIs)

| Service | Terms | Use |
|---|---|---|
| [Jamendo API](https://developer.jamendo.com) | Jamendo API terms; songs under their own CC licences | Catalogue, streaming, permitted downloads (app key from build secrets) |
| [Audius API](https://docs.audius.org) | Audius API terms | Catalogue, streaming, permitted downloads |
| [Internet Archive](https://archive.org/advancedsearch.php) | Per-item licences (netlabels collection, CC and public domain) | Catalogue, streaming |
| [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) | Core data CC0; 1 request/s, identifying User-Agent | Fixing names, albums and genres of untagged local files |
| [Cover Art Archive](https://coverartarchive.org) | Per-image terms | Album artwork for local files that have none |
| [LRCLIB](https://lrclib.net/docs) | Free, no key | Synced and plain lyrics (cached on the device) |
| [Radio Browser](https://api.radio-browser.info) | Free community directory, no key | Live station listings; audio streams come straight from each station |

## Build tooling only (not shipped)

| Component | Version | Licence | Use |
|---|---|---|---|
| [resvg / usvg / tiny-skia](https://github.com/linebender/resvg) | 0.51 / 0.12 | Apache-2.0 OR MIT / BSD-3-Clause | Rendering SVG brand sources (`xtask`) |
| [image](https://github.com/image-rs/image) | 0.25 | MIT OR Apache-2.0 | PNG/BMP encoding (`xtask`) |
| [ico](https://github.com/mdsteele/rust-ico) | 0.6 | MIT | Windows `.ico` files (`xtask`) |
| [base64](https://github.com/marshallpierce/rust-base64) | 0.23 | MIT OR Apache-2.0 | Embedding previews (`xtask`) |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0 | MIT OR Apache-2.0 | Errors (`xtask`) |
| [potrace](https://potrace.sourceforge.net/) | 1.16 | GPL-2.0-or-later | Vectorising the supplied logo (run as an external program; no code linked or shipped) |
| [Pillow](https://python-pillow.org/) | 13 | MIT-CMU (HPND) | Logo vectoriser script |
| [Playwright](https://playwright.dev/) | system | Apache-2.0 | Design-preview screenshots |
| [dioxus-cli](https://github.com/DioxusLabs/dioxus) | 0.7.10 | MIT OR Apache-2.0 | Android/web bundling; its generated Gradle project uses AndroidX (Apache-2.0) |

## Reused code and references

No third-party code has been copied into this repository. Spotify, Deezer, YouTube Music,
Apple Music and the Dynamic Island references listed in the brief are studied for
interaction patterns only.
