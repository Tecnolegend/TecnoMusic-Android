# Security

## Reporting a problem

Please report security problems privately:
[Security → Report a vulnerability](https://github.com/Tecnolegend/TecnoMusic-Android/security/advisories/new).
Include the version, the steps and what an attacker could do. Please don't open a public issue until a
fix is out. TecnoMusic is maintained by one person, [Tecnolegend](https://github.com/Tecnolegend), so
there is no guaranteed response time and no bounty.

Only the [latest release](https://github.com/Tecnolegend/TecnoMusic-Android/releases/latest) gets fixes.

## Checking your download

Install TecnoMusic only from this repository's releases page. Every APK is signed with the same key. Its
certificate's SHA-256 fingerprint is:

```
8d92e3667bb3a5e3b450dd676e25ccc79c04e487c77f8919b699ec1d1bba77e4
```

Check it with Android's build tools:

```sh
apksigner verify --print-certs TecnoMusic-*.apk
```

Each release also lists the SHA-256 of its files. Android itself refuses an update that is signed with
a different key, so once you have the real app, a fake one can't replace it.

## How the app is protected

- **One way out.** Every request made by the engine goes through one module,
  [`net.rs`](crates/tecno-core/src/net.rs), which refuses everything while the phone is offline. The
  interface itself loads only cover images from the internet.
- **Encryption.** Connections use HTTPS with certificate checks (rustls, Mozilla's root certificates).
  The one exception is live radio: many stations only broadcast over plain HTTP, so someone on the
  same network could see or alter that audio.
- **Untrusted input.** Audio files, tags and server replies are read by memory-safe Rust code, with one
  exception: Opus audio is decoded by the C library libopus. Replies have size limits, and stalled
  connections time out.
- **Private storage.** The library, history and downloads are in the app's private folder. Backups are
  off.
- **Few entry points.** Only the main screen is open to other apps. The playback service, the widget
  and their buttons are not exported.
- **No remote code.** The interface is part of the APK. The app loads no web pages or scripts from the
  internet and does not update itself.
- **Small permission list.** See [PRIVACY.md](PRIVACY.md#permissions).

## Known limits

- *Show on Discord* uses Discord's Social SDK, which is closed source and does its own networking, outside
  the module above. It is loaded only after you turn the setting on. Its sign-in
  screen, voice service, and microphone and Bluetooth permissions are removed from the app.
- The Jamendo client ID is built into the app. It is masked, but anyone determined can extract it. It
  identifies the app, not you, and gives no access to any account.
- The app has not had an independent security audit.
