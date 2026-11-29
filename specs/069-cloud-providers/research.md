# Research: Other cloud providers (069)

Written from memory of each provider's public API, without reading the documentation again
for this step. A cell marked **unconfirmed** must be checked against the provider's
documentation before the step that builds on it. The Put.io column is what the code does
today.

## The common operations

| | Put.io | Real-Debrid | AllDebrid | Premiumize | TorBox |
|---|---|---|---|---|---|
| Add by magnet | yes (`transfers/add`) | yes (`torrents/addMagnet`), then files must be selected before it starts | yes (`magnet/upload`) | yes (`transfer/create`) | yes (`torrents/createtorrent`) |
| Add by .torrent | yes (upload endpoint) | yes (`torrents/addTorrent`) | yes (`magnet/upload/file`) | yes (file on `transfer/create`) | yes (file on `createtorrent`) |
| Add by URL (hoster or direct link) | yes, a transfer | not a transfer: a link is "unrestricted" at once | not a transfer: `link/unlock` | yes, a transfer | yes, a separate "web download" list; **unconfirmed** |
| List transfers and state | yes | yes (`torrents`); own status words | yes (`magnet/status`); numeric status codes | yes (`transfer/list`) | yes (`torrents/mylist`) |
| List files and folders | a folder tree | no tree: each torrent lists its files | no tree: files per magnet | a folder tree (`folder/list`) | no tree: files per torrent; **unconfirmed** |
| Get a download link | `files/{id}/url` | two steps: the torrent's hoster link, then `unrestrict/link` | two steps: the magnet's link, then `link/unlock` | on the item (`link`) | `torrents/requestdl` |
| Delete | files and folders | the torrent (`torrents/delete`); no single file | the magnet (`magnet/delete`) | `item/delete`, `folder/delete` | `controltorrent` delete; **unconfirmed** |
| Account | `account/info` | `user` | `user` | `account/info` | `user/me` |
| Space used and free | yes, bytes | no quota in bytes; a cap on active torrents, **unconfirmed** | no quota in bytes; **unconfirmed** | used as a fraction of the plan; **unconfirmed** | plan limits on active downloads, no byte quota; **unconfirmed** |

## Where they differ from Put.io

| | Put.io | Real-Debrid | AllDebrid | Premiumize | TorBox |
|---|---|---|---|---|---|
| Folders, move, rename | yes | no | no | yes; **unconfirmed** which of move/rename | no; **unconfirmed** |
| Save a transfer into a chosen folder | yes (`save_parent_id`) | no | no | yes (`folder_id`); **unconfirmed** | no |
| Id model | 64-bit numbers for files and transfers | strings | numbers for magnets; links are strings | strings | numbers; **unconfirmed** |
| Sign-in | OAuth (device code), token | API token, or OAuth device flow for open-source apps; **unconfirmed** | API key, or a PIN flow; an `agent` name is required; **unconfirmed** | API key, or OAuth device flow; **unconfirmed** | API key |
| Subtitle lookup | yes | no | no | no | no |
| MP4 conversion | yes | streaming transcodes only; **unconfirmed** | no; **unconfirmed** | no; **unconfirmed** | no; **unconfirmed** |
| Zip of several files | yes | no | no | yes (`zip/generate`); **unconfirmed** | yes, a zip link per torrent; **unconfirmed** |
| Pick files inside a torrent | yes (feature 070) | yes, required (`selectFiles`) | no; **unconfirmed** | no; **unconfirmed** | **unconfirmed** |
| Search | yes | no | no | **unconfirmed** | no; **unconfirmed** |
| Retry a failed transfer | yes | no; add again | `magnet/restart`; **unconfirmed** | **unconfirmed** | **unconfirmed** |
| Callback when a transfer is done | yes (`callback_url`) | no | no | no; **unconfirmed** | no; **unconfirmed** |
| Rate limits | yes; headers say when to retry, and the client obeys | about 250 requests a minute; **unconfirmed** | per second and per minute caps; **unconfirmed** | **unconfirmed** | per endpoint; **unconfirmed** |
| Link expiry | **unconfirmed** | **unconfirmed** | **unconfirmed** | **unconfirmed** | hours; **unconfirmed** |
| Links locked to an IP | **unconfirmed** | yes in effect: use from several IPs at once is refused; **unconfirmed** in detail | server and VPN addresses can be refused; **unconfirmed** | **unconfirmed** | **unconfirmed** |
| Auth on the download request | the token is added to Put.io hosts | none (the link carries it); **unconfirmed** | none; **unconfirmed** | none; **unconfirmed** | none (token in the link); **unconfirmed** |
| "Cached" instant transfers | no | yes | yes | yes | yes |

## What this means for the interface

1. **No tree on three of four.** `list_files(parent)` and `file(id)` assume a tree with
   folder 0 at the root. A provider without one can present each finished transfer as a
   folder under the root. That keeps the downloader as it is, and needs an id for "file N
   of transfer T" (a reason for `RemoteId` to stop being a bare number).
2. **Download links are made on demand** on Real-Debrid and AllDebrid, and may expire or be
   tied to an IP everywhere. `download_link` is already async and fallible for this. The
   queue row's stored link is the part that has to change (fetch at start, not at queue).
3. **Delete is per transfer** on the providers without a tree; "delete after download"
   has to wait for the last file of a transfer.
4. **Space**: `AccountInfo`'s disk numbers have no meaning on three of four. The storage
   page and the free-space checks need a "not known" (a `Capabilities` flag, later).
5. **Real-Debrid needs a file selection before a torrent starts**; its `add_transfer`
   selects all files unless feature 070's pick is passed down.
6. **Add by URL is not a transfer** on Real-Debrid and AllDebrid: a hoster link turns
   into a download link at once and never appears in a list.

## Where Put.io is used directly today (the survey)

| Crate | Uses | After step 1 |
|---|---|---|
| `putio-sync-download` | walk, file, list, transfers, link, GET, delete; rename/move; MP4 | interface, except rename/move (hatch) and MP4 (`arrived.rs`) |
| `putio-sync-api` | handlers and routes for files, transfers, downloads, stats, library, profile, releases, subtitles, watcher; setup and sign-in | interface, except the hatch rows in the spec and setup/sign-in |
| `putio-sync-arr` | add, list, delete, cancel; category folders | interface, except `create_folder` (hatch) |
| `putio-sync-storage` | account, walk, transfers, delete | interface |
| `putio-sync-precheck` | walk, transfers; clear finished | interface; clearing only on Put.io |
| `putio-sync-daemon` | stall check; builds the client | stall check on the interface |
| `putio-sync-doctor`, `-dlna`, `-subtitles`, `-file-manager`, `-core`, `-pipeline`, `-cli` | see the spec's second table | unchanged, on the Put.io client |
