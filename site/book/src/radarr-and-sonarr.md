## Radarr and Sonarr

putio-sync can be a download client for Radarr and Sonarr. It answers the Transmission RPC
at `/transmission/rpc` on the API port, so the apps add it as a **Transmission** client. They
send it magnets and .torrent files; putio-sync adds each to Put.io, downloads the result, and
reports progress and completion with the local path, so the apps import it themselves.

Everything below is set in the web UI under Settings → Radarr / Sonarr. Saves apply without a
restart and keep the rest of `config.toml`. The client needs the API listener and the database
(the `daemon` has both). The Status page shows item counts and when each app last connected.

### Set up automatically

1. Click **Set up automatically**. putio-sync looks for Radarr and Sonarr for up to 10 s: at
   the `radarr` and `sonarr` container names, the Docker host, this machine and the address
   your browser used, on ports 7878 and 8989. It never scans the network. If yours isn't found,
   type its address (a bare host like `nas` tries both ports).
2. Pick the app and paste its API key (Settings → General in the app). Tick **Remember** to
   save it as an application. **Disable Torrent Blackhole** is off unless you tick it.
3. Check the preview, then **Set up**. putio-sync turns its download client on (generating a
   password if it has none), then has the app test each address it might use for putio-sync
   (`putio-sync`, the Docker host, …) and saves the client with the first that passes. A
   failed test leaves nothing in the app. Running it again updates the client in place.
4. The steps go on: the folder (see [Path mapping](#path-mapping)), then the recommended
   settings. A saved application's **Set up** button runs the same steps; each is safe to run
   again, so it also fixes a client or mapping that drifted. **Done** closes them.

### Download client and applications

- **Download client**: on/off, username and password (with Generate). After a password change,
  the page offers to update the apps' clients.
- **Applications**: Add Radarr / Add Sonarr, then Test and Save, like in Prowlarr. Each row
  shows the category read from that app's putio-sync client, and whether the app can see the
  download folder. Delete removes it from putio-sync only.

### Manual setup

The section can still be written by hand:

```toml
[arr]
enabled = true
# password = "..."   # or PUTIO_SYNC_ARR_PASSWORD (preferred)
```

Then in Radarr or Sonarr, open Settings → Download Clients → + → Transmission and set:

- Host: the putio-sync machine. Port: `15432`. URL Base: `/transmission/`.
- Username: `putio-sync`. Password: the one above.
- Category: for example `radarr` or `sonarr`.

Click Test in the app. Settings in the web UI shows the values to enter.

### How it works

- The category picks the folder. A Sonarr item with category `sonarr` goes to Put.io's
  `sonarr` folder (created if missing) and is downloaded to `<target_directory>/sonarr/`.
  That is also the path the app imports from. Categories may be nested, like `movies/4k`.
- Progress counts in two halves: the first half is Put.io's transfer, the second the local
  download. The item is complete once every file is on disk.
- The usual download rules apply: blocked extensions, the filters and the queue.
- When the app removes an item, putio-sync cancels the transfer. When the item had finished,
  or the app asked to delete data, it also deletes the files on Put.io. Deleting data also
  removes the local files. The files of a finished item stay on Put.io when one of them is not
  known to be good here: a file of the same size was already on disk and never compared with
  Put.io's, a verify run found the local copy bad and queued it again, or a verify run's
  problem with it is still open (a report-only mismatch, a missing file). The log says so.
- A Put.io error, or a release with only blocked files (for example just an `.exe`), shows as
  an error in the app's queue.
- Put.io is checked at most every 20 seconds while an app is polling.

### Blocklisting failed releases

Radarr and Sonarr show a Transmission item with an error as a warning; they don't blocklist
it or search again on their own. To have putio-sync do it, add the app under Applications (or
set it up with Remember ticked). By hand:

```toml
[[arr.servers]]
kind = "sonarr"                     # or "radarr"
url = "http://192.168.1.10:8989"
# name = "Sonarr 4K"                # optional
# api_key = "..."                   # or PUTIO_SYNC_SONARR_API_KEY / PUTIO_SYNC_RADARR_API_KEY
```

When an item fails, putio-sync finds the app whose putio-sync client has that item's category,
removes the item from its queue and blocklists the release, so the app searches again. The
categories are read from each app at startup, every 15 minutes, and on Test, Save and setup.
Failed calls are retried, up to 5 times. A `category` from older versions is ignored; the UI
warns when it differs from the app's client.

### Path mapping

Radarr and Sonarr import from putio-sync's download folder, so they must see it. The simplest
setup mounts the same host folder at the same path in every container:

```yaml
services:
  putio-sync:
    volumes:
      - /volume1/downloads:/downloads   # target_directory = "/downloads"
  sonarr:
    volumes:
      - /volume1/downloads:/downloads
```

If an app sees it under another path, for example `/data/downloads`, add a Remote Path
Mapping in the app (Settings → Download Clients → Remote Path Mappings): Host is the putio-sync
host in its download client (e.g. `putio-sync`), Remote Path `/downloads/`, Local Path
`/data/downloads/`.

Test in Settings → Radarr / Sonarr, and every setup, checks this: the app applies its
mappings and lists the folder's parent. It shows "Folder visible", or which path the app could
not see with its mappings.

**Set up** works the mapping out for you. putio-sync makes an empty folder with a random name,
`putio-sync-check-…`, in its download folder, and looks for it through the app's own folder
browser: first next to the app's library folders, then from the top, trying names like
`data`, `downloads` and `media` first and skipping system folders (at most 60 folders and
20 s). The folder is removed straight after. Where it's found:

- where the app already reads it: nothing to do, "Folder visible";
- elsewhere: it proposes **Create mapping** (or **Change mapping** when a mapping for the
  putio-sync host is wrong), for example `/downloads/ → /data/downloads/`;
- at the same path, but a mapping hides it: **Remove mapping**;
- nowhere: it says where it looked; mount the folder in the app and run it again.

Nothing is written until you confirm. putio-sync checks again just before writing, so a
stale page or a second click changes nothing, then shows the check's new result.

Two settings are shown as recommendations, each with **Turn on**, never changed on their
own: **Completed Download Handling** (older versions only; newer ones always have it on)
and **Import Extra Files** with `srt`, so subtitles are imported with the video.

### The qBittorrent API

putio-sync also answers qBittorrent's Web API v2 at `/api/v2/` on the same port, with the
same user name and password. Use it for tools that only speak qBittorrent: autobrr,
cross-seed and phone apps such as nzb360. Radarr and Sonarr can use it too (client type
**qBittorrent**), but the Transmission client above is the one **Set up automatically**
adds. In a tool, enter the host and port (`http://<host>:15432`), leave any URL base empty,
and give the user name `putio-sync` and the `[arr]` password. It is off unless `[arr]` is
enabled.

A torrent is the same thing as in the Transmission API: a Put.io transfer plus its local
download. Both APIs show the same items.

| Path under `/api/v2/` | What it does |
|---|---|
| `auth/login`, `auth/logout` | Sign in (`Ok.` and a `SID` cookie, or `Fails.`), sign out |
| `app/version`, `app/webapiVersion` | `v4.6.7` and `2.9.3` |
| `app/preferences`, `app/buildInfo`, `app/defaultSavePath` | Fixed answers; `save_path` is the download folder |
| `torrents/add` | Magnets or links in `urls`, or .torrent files as `multipart/form-data`; `category` and `savepath` |
| `torrents/info` | The list; `filter`, `category`, `hashes`, `sort`, `reverse`, `limit`, `offset` |
| `torrents/properties`, `torrents/files`, `torrents/trackers` | One torrent, by `hash` |
| `torrents/categories`, `createCategory`, `removeCategories` | Categories and their folders |
| `torrents/setCategory` | Accepted for the category the torrent has; another one is refused (409) |
| `torrents/pause`, `stop`, `resume`, `start` | Pause or resume the local download |
| `torrents/delete` | Remove; `deleteFiles=true` also deletes the local files |
| `sync/maindata`, `transfer/info` | The list and speeds for apps that poll |

Answers that differ from a real qBittorrent:

- **States.** `queuedDL` while Put.io queues the transfer, `downloading` while Put.io or
  putio-sync downloads, `pausedDL` when paused, `error` when it failed, and `pausedUP` once
  every file is on disk and the processing steps are done. Nothing is ever `uploading`:
  putio-sync doesn't seed.
- **Fixed values.** Ratio `0` with ratio limit `0`, seeding time `0`, peers and seeds `0`,
  uploaded `0`, availability `-1`, no tags, and one tracker, `https://put.io/`, shown as
  working. With the ratio limit reached and the state `pausedUP`, Radarr and Sonarr may
  remove an item after import, as with Transmission.
- **Hash.** The real v1 infohash, from the magnet or the .torrent. An add without one (a
  v2-only magnet) is refused; there is no made-up hash.
- **Files.** `torrents/files` lists the files on disk once the download has started (up to
  5,000). Before that it is one entry with the item's name and size. Priorities are not
  changed through this API.
- **Folders.** The category is the folder, as above. `savepath` is used when given and must
  be inside the download folder; anything else is refused with 409. A category's
  `savePath` is always `<download folder>/<category>`.
- **Pause** stops the local download. The Put.io transfer goes on.
- **Accepted and ignored** (200, nothing changes): share limits, queue priority, force
  start, reannounce, recheck, automatic management, speed limits, sequential download, tags.
  Options on an add other than `urls`, the files, `category` and `savepath` are ignored
  too, so a torrent added as paused starts.
- **Refused.** `torrents/delete` with `hashes=all` (400), because the items are shared with
  Radarr and Sonarr. Every other path answers 404, such as `app/setPreferences`,
  `torrents/rename` and the RSS and search APIs.
- `sync/maindata` always sends the full list (`full_update` is true).

Sign-in works like qBittorrent's, with these limits. The password is compared in constant
time, and wrong ones count against the Transmission API's failure counter: after 5 the
address gets 403 for a minute. The `SID` cookie is random (244 bits), `HttpOnly` and
`SameSite=Strict`, limited to `/api/v2`, and `Secure` behind an HTTPS proxy. A session ends
after an hour unused, after a day, on sign-out, on a restart, and when the password or user
name changes. At most 64 are kept. Changes need a POST, and a request from a browser page
on another site is refused. The password and the cookie are never logged.

Setup guides: [autobrr](https://devclinton.github.io/putio-sync/docs/guides/autobrr.html),
[cross-seed](https://devclinton.github.io/putio-sync/docs/guides/cross-seed.html) and
[phone apps](https://devclinton.github.io/putio-sync/docs/guides/qbittorrent-apps.html).

### The blackhole

- The torrent watcher keeps working. A Torrent Blackhole client pointed at a watched folder can
  stay as a fallback at a lower priority. Blackhole items don't report progress or failures.

### Secrets

The password and API keys come from the config file or the env variables above, which win.
They are never logged or sent back by the API. The UI shows only whether each one is set. A
settings save from the UI keeps the ones in the file and never writes env-only values.
