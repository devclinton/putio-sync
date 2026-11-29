## Media Server

putio-sync can show the files it downloads to TVs and media players on your home network
(DLNA / UPnP). Players find it by name, browse the shared folders and stream with seeking.
It is read-only: players can't change or delete anything. It runs under `daemon`, and is off
until you turn it on in **Settings › Media server** or in the config:

```toml
[dlna]
enabled = true
name = "putio-sync"                  # what players show, up to 64 characters
port = 8200                          # not 1900, and not the API's or metrics' port
bind = []                            # empty is every LAN IPv4 address
roots = ["downloads", "cat:radarr"]  # downloads, cat:<folder>, watch:<path>, putio
# putio_folder = 123456              # the Put.io folder shown as "Put.io"; unset is the synced folder
```

- **Shared folders** are `downloads` (the download folder), `cat:<name>` (one subfolder, so
  sharing `cat:radarr` hides `sonarr`), `watch:<path>` (one of `[watch] paths`) and `putio`.
  Only video, audio and picture files are listed; hidden files, `.downloading` partials and
  symlinks that leave the shared folder are never shown or served.
- **Put.io** shows one Put.io folder and plays its files without downloading them first. A
  video Put.io has converted to MP4 plays as the MP4; otherwise the original plays. If Put.io
  can't be reached, the local folders keep working and Settings shows the error. With no
  `putio_folder`, it shows the folder the sync mirrors (your whole Put.io account).
- **Stream mode** keeps media on Put.io instead of downloading it, and the `putio` root
  serves it. Set it for the whole account or per folder:

  ```toml
  [download]
  mode = "stream"      # or "download" (the default); a folder rule's `mode` overrides it
  stream_mp4 = true    # ask Put.io for an MP4 version of each new non-MP4 video (default)
  ```

  Files in stream mode are never queued and never deleted after download. The type filter,
  patterns and `delete_blocked` still apply, so junk can still be removed from Put.io.
  Radarr/Sonarr items and a "Download" click on the Put.io page download anyway. Settings ›
  Downloads warns when stream mode is used but the media server or its Put.io root is off,
  with a button that turns them on; `doctor` reports the same.
- **Organise TV shows on Put.io**: the Put.io page's **Organise** panel can move streamed
  episodes into `TV Shows/Show/Season NN/` and name them `Show - S02E05 - Title.mkv`, read
  from the release name (season packs, `1x05`, `S01E01E02`, years and subtitle languages
  included). Each move is planned first and made when you tick it and press **Apply**,
  or at once with `apply = "auto"`; **Undo** puts the file back in its folder under its
  old name. **Find files** plans moves for files streamed before you turned it on.
  A target folder outside stream mode is refused, so a move never makes the next sync
  download the file. Plugins' folder and rename rules win when `use_plugins` is on.
- **Organise movies on Put.io**: the same panel moves streamed films into
  `Movies/Movie (Year)/Movie (Year).mkv`. A file with an obfuscated name takes the film
  from its release folder; `CD2` becomes `- part2`. Trailers, featurettes,
  behind-the-scenes, deleted scenes and interviews go into the film's `Trailers`,
  `Featurettes`, `Behind The Scenes`, `Deleted Scenes` or `Interviews` folder, which Plex
  and Jellyfin read as extras. Samples are never moved. Names without a year are left alone.

  ```toml
  [organise]
  tv = true
  tv_folder = "TV Shows"   # from the Put.io root
  movies = true
  movies_folder = "Movies"
  apply = "preview"        # or "auto"
  use_plugins = true
  ```
- **Who can see it**: anyone on your home network can browse and play what you share. There
  is no password in UPnP, so share only what the whole household may see.
- **Limits**: discovery answers only players on a subnet the server is on (one reply set
  per player every 2 seconds), at most 16 media streams play at once (the 17th gets a 503
  and the player retries), and the shared folder names and server version are not
  announced. Watch folders show their last path component as the title.
- **Docker**: discovery uses multicast, which bridge networking hides. Run the container
  with `network_mode: host` (see [INSTALLATION.md](../../../INSTALLATION.md#docker)); on a bridge the
  status says "No LAN interface".
- **Status**: Settings › Media server shows whether it is running, the address players use,
  streams playing and players seen in the last hour. `GET /media-server/status` returns the
  same, and the `putio_sync_dlna_*` metric families count requests, bytes and streams.
- `PUTIO_SYNC_DLNA_ENABLED`, `PUTIO_SYNC_DLNA_NAME` and `PUTIO_SYNC_DLNA_PORT` override the
  matching settings.
