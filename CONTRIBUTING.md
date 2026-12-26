# Contributing

Bug reports, fixes and ideas are welcome. TecnoMusic is made and maintained by
[Tecnolegend](https://github.com/Tecnolegend), who decides what goes in.

**Reporting a bug.** [Open an issue](https://github.com/Tecnolegend/TecnoMusic-Android/issues/new/choose)
with your phone, Android version, the app version (Settings, top of the page) and the steps that cause
it. For security problems, follow [SECURITY.md](SECURITY.md) instead.

**Changing code.** For anything larger than a small fix, open an issue first so we agree on the
direction. [How it works](docs/HOW-IT-WORKS.md) explains the parts, and the
[README](README.md#build-it-yourself) how to build. Before sending a pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --features tecnomusic/desktop -- -D warnings
cargo test --workspace --features tecnomusic/desktop
```

- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org) (`fix: …`, `feat: …`).
- Put logic in `tecno-core` with a test, and keep `tecno-ui` about showing it.
- Every network request goes through `tecno_core::net::Net`.
- New dependencies need a permissive licence and a line in [THIRD_PARTY.md](THIRD_PARTY.md).
- Never commit API keys, keystores or `.env`.

**What won't be merged:** sources that bypass a service's terms, DRM or an artist's download setting
(for example, extracting audio from YouTube or Spotify), and ads, analytics or tracking.

Contributions are accepted under the project's [MIT licence](LICENSE).
