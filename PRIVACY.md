# Privacy

TecnoMusic has no account, no ads, no analytics, no crash reporting and no server of its own.
Nothing about you or your listening is sent to Tecnolegend. This page lists what the app stores and
every outside service it talks to, so you can check it against the
[source code](https://github.com/Tecnolegend/TecnoMusic-Android).

Last updated: 28 December 2026, for version 0.7.1.

## What stays on your phone

All of this is kept in the app's private storage, which other apps can't read:

- your library index (titles, artists, albums, file locations) and small copies of covers
- liked songs, playlists, bookmarks and edited names
- play history, skips and "Not interested", used for recommendations and your listening stats
- tempo, energy and loudness measured from your songs
- recent searches, settings and the last queue
- downloaded songs, saved lyrics

Your music files are only read. They are never uploaded, and editing names in the app does not change
the files.

The app opts out of Android's cloud backup and device transfer. Uninstalling TecnoMusic, or clearing its
data in Android's settings, deletes all of the above, **including downloads made in the app**.

## What is sent over the internet

As with any website, a service you connect to can see your IP address and that the request came from
TecnoMusic (`TecnoMusic/<version>`). The app adds no name, device ID or advertising ID.

| Service | When | What it receives |
|---|---|---|
| [Jamendo](https://www.jamendo.com), [Audius](https://audius.co), [Internet Archive](https://archive.org) | You search, open a mood or genre, or Home loads its online rows | The search words, or a genre or style. Home's rows and song radio ask for styles you play often |
| The same services and the hosts that store their files | You stream or download a song, or its cover is shown | Which song or cover is requested |
| [Radio Browser](https://www.radio-browser.info) | You search, or open live radio; Home may show stations | Search words or a style. Playing a station adds one to its public play count |
| The radio station itself | You play it | A normal stream connection. Some stations only offer unencrypted HTTP |
| [MusicBrainz](https://musicbrainz.org) and [Cover Art Archive](https://coverartarchive.org) | A song on your phone has no cover, artist or title | Its title and artist, or its file name if it has no tags |
| [LRCLIB](https://lrclib.net) | You open lyrics and the song has none of its own | Title, artist and length |
| [Discord](https://discord.com) | Only if you turn on **Show on Discord** and a song is playing | Its title, artist, album, cover link and timing, passed to the Discord app on your phone |

**Show on Discord is off by default.** It makes what you play visible to anyone who can see your Discord
profile, and disappears when you pause. TecnoMusic never sees your Discord account or password. Covers
from your own files are not sent; the TecnoMusic logo is shown instead. It uses Discord's own software,
which is not loaded until you turn it on, and is missing from builds made without it.

These services have their own privacy policies.

### Turning it off

- **Settings → Library → Find covers and lyrics** stops the MusicBrainz, Cover Art Archive and LRCLIB
  lookups.
- **Settings → Display → Show on Discord** clears your Discord profile when you turn it off.
- With no internet connection the app makes no requests at all, and your own songs and downloads keep
  working. Android's app settings on some phones can also block mobile data for a single app.

## Permissions

| Permission | Why | Needed? |
|---|---|---|
| Music and audio (storage on Android 11 and 12) | Find and play songs on the phone | Only for your own files. You can say no and just stream |
| Notifications | Playback controls in the notification | Optional |
| Internet, network state | Streaming, covers, lyrics; noticing when you are offline | Granted by Android |
| Foreground service, wake lock | Keep playing with the screen off | Granted by Android |
| Display over other apps | The floating player | Off unless you turn it on |

"Shake to skip" reads the motion sensor while that setting is on. The readings are not stored.

TecnoMusic never asks for your location, contacts, camera, microphone or files other than audio.

## Children

The app collects no personal data from anyone, including children. Streamed catalogues can contain
explicit lyrics.

## Changes and questions

Changes to this page are visible in the repository's history. Questions:
[open an issue](https://github.com/Tecnolegend/TecnoMusic-Android/issues).
