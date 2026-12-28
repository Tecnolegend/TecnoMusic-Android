# How TecnoMusic works

TecnoMusic is a Rust program with a small Kotlin shell around it. Rust plays the music, keeps the
library and draws the interface; Kotlin connects it to Android: the notification, the lock screen,
headset buttons, the widget and permissions.

```
 Interface      crates/tecno-ui        Dioxus components, shown in Android's WebView
     │
 Engine         crates/tecno-core      playback, library, streaming, recommendations
     │
 App            apps/tecnomusic        starts both; talks to Android over JNI
     │
 Android shell  apps/tecnomusic/android (Kotlin) media session, service, widget
```

The engine knows nothing about Android or the interface, so it can be tested on a computer and used
from the command line (`crates/tecno-cli`).

## Playing a song

```
file or stream → decode → resample → effects and equalizer → ring buffer → speaker
     (Symphonia, libopus)   (rubato)                          (0.4 s)      (AAudio)
```

One thread decodes and fills a short buffer. The audio callback only copies samples out of it: it never
waits for a lock, a file or memory, because any of those could cause a click.

**Gapless.** Twenty seconds before a song ends, the next one is opened on a helper thread. When the last
sample of the first song is written, the next sample is the first of the second. Crossfade mixes the two
with equal-power curves instead.

**Seeking and skipping** swap in a new, empty buffer, so you never hear the tail of the old one.

**Streams** are kept in memory while you listen. If the connection drops, the app asks the server to
continue from the byte where it stopped. Seeking inside a stream reuses what has already arrived.

**Unplugging** headphones or losing Bluetooth pauses the music, and the app moves to the new audio
device.

## Listening to your library

Each song on the phone is measured once, in the background, without any network:

- **tempo**, from how often the energy in the sound rises
- **energy**, from loudness, brightness and how busy the rhythm is
- **loudness**, for *Even volume*
- **silence** at both ends, for *Skip silence*
- the **waveform** you see in the seek bar

*Flow* picks songs near the energy you chose and orders them so each one follows naturally. *Sound map*
places every song by tempo and energy. *Smooth* does the same for the songs waiting in your queue.

The worker rests half of the time, and the song that is playing goes first.

## Finding your music

The scanner looks through the phone's shared storage and SD cards, and skips app data, camera and
notification folders and anything marked `.nomedia`. It reads tags with lofty, and only looks again at
files that changed. Very short files, voice notes and sound effects are recognised and hidden, and so are
second copies of the same song.

The library is one SQLite database with full-text search, in the app's private storage.

If a song has no cover or no tags, its title and artist are looked up in MusicBrainz, at most one request
a second. You can turn this off in Settings.

## Recommendations

Finishing a song, skipping it, liking it or tapping "Not interested" each count for or against its artist
and style. Older signals fade, with a half-life of 30 days. Mixes, "Recommended for you" and song radio
all come from that profile, which is built and kept on the phone. To fill the online rows, the app asks
the catalogues for popular songs in your styles and ranks the answers itself.

## Where online music comes from

| Source | What | Downloads |
|---|---|---|
| Jamendo | Independent artists, Creative Commons | If the artist allows it |
| Audius | Artists who publish there themselves | If the artist allows it |
| Internet Archive | Netlabel releases, Creative Commons and public domain | Yes, licence shown |
| Radio Browser | Live stations | No |

The app only uses these services' public interfaces. Songs that need payment or a special account are
left out. A song without a *Download* button is one whose artist hasn't allowed it.

## Show on Discord

When you turn it on, the engine describes the playing song (title, artist, album, times) and a small
bridge gives that to Discord's Social SDK, which passes it to the Discord app on the same phone. There is no
Discord sign-in. Skipping quickly sends only the song you stop at, and pausing clears it.

## The interface

The interface is written in Rust with Dioxus and drawn by Android's WebView, from files inside the APK.
Playback position has its own signal, so a ticking clock redraws the seek bar and nothing else. Long lists
only build the rows on screen, and covers load at the size they are shown. If scrolling drops frames, the
app turns off blur for that session.

The theme is red on black. It takes another colour only while the playing song's cover clearly has one.

## Building and releasing

`cargo xtask android` compiles the engine for 64-bit ARM and x86, adds the Kotlin shell, runs Gradle, then
checks the signature and the 16 KB memory-page alignment newer phones need. See
[Build it yourself](../README.md#build-it-yourself).
