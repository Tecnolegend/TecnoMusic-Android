# Third-party components

Direct dependencies and bundled assets, with their licences. A full transitive licence
report (`cargo about`) and a `cargo deny` licence gate are planned for M6.

## Shipped in the app

| Component | Version | Licence | Use |
|---|---|---|---|
| [Dioxus](https://github.com/DioxusLabs/dioxus) | 0.7.10 | MIT OR Apache-2.0 | UI framework (WebView renderer) |
| [tracing](https://github.com/tokio-rs/tracing) | 0.1.45 | MIT | Logging |
| [Inter](https://github.com/rsms/inter) font | 4.1 | SIL OFL 1.1 (`crates/tecno-ui/assets/Inter-LICENSE.txt`) | UI typeface, bundled (no network fetch) |

Planned engine crates (added in M1+, verified then): symphonia, cpal, rubato, lofty,
rusqlite (bundled SQLite, public domain), reqwest + rustls, tokio, serde, thiserror.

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
