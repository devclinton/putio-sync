# Research: Other cloud providers (069)

Written from memory of each provider's public API. The Real-Debrid column was then
checked against Real-Debrid's API documentation (step 2, 2026-11-29); the section
"Real-Debrid, checked" below says what the page confirms, corrects and leaves out, and it
wins over the tables where they differ. The AllDebrid, Premiumize and TorBox columns are
still from memory. A cell marked **unconfirmed** must be checked against the provider's
documentation before the step that builds on it. The Put.io column is what the code does
today.

## The common operations

| | Put.io | Real-Debrid | AllDebrid | Premiumize | TorBox |
|---|---|---|---|---|---|
| Add by magnet | yes (`transfers/add`) | yes (`torrents/addMagnet`), then files must be selected before it starts | yes (`magnet/upload`) | yes (`transfer/create`) | yes (`torrents/createtorrent`) |
| Add by .torrent | yes (upload endpoint) | yes (`PUT torrents/addTorrent`) | yes (`magnet/upload/file`) | yes (file on `transfer/create`) | yes (file on `createtorrent`) |
| Add by URL (hoster or direct link) | yes, a transfer | not a transfer: a link is "unrestricted" at once | not a transfer: `link/unlock` | yes, a transfer | yes, a separate "web download" list; **unconfirmed** |
| List transfers and state | yes | yes (`torrents`); own status words | yes (`magnet/status`); numeric status codes | yes (`transfer/list`) | yes (`torrents/mylist`) |
| List files and folders | a folder tree | no tree: each torrent lists its files | no tree: files per magnet | a folder tree (`folder/list`) | no tree: files per torrent; **unconfirmed** |
| Get a download link | `files/{id}/url` | two steps: the torrent's hoster link, then `unrestrict/link` | two steps: the magnet's link, then `link/unlock` | on the item (`link`) | `torrents/requestdl` |
| Delete | files and folders | the torrent (`torrents/delete`); no single file | the magnet (`magnet/delete`) | `item/delete`, `folder/delete` | `controltorrent` delete; **unconfirmed** |
| Account | `account/info` | `user` | `user` | `account/info` | `user/me` |
| Space used and free | yes, bytes | no quota in bytes; a cap on active torrents (`torrents/activeCount`) | no quota in bytes; **unconfirmed** | used as a fraction of the plan; **unconfirmed** | plan limits on active downloads, no byte quota; **unconfirmed** |

## Where they differ from Put.io

| | Put.io | Real-Debrid | AllDebrid | Premiumize | TorBox |
|---|---|---|---|---|---|
| Folders, move, rename | yes | no | no | yes; **unconfirmed** which of move/rename | no; **unconfirmed** |
| Save a transfer into a chosen folder | yes (`save_parent_id`) | no | no | yes (`folder_id`); **unconfirmed** | no |
| Id model | 64-bit numbers for files and transfers | strings for torrents and downloads; a file is a number inside its torrent | numbers for magnets; links are strings | strings | numbers; **unconfirmed** |
| Sign-in | OAuth (device code), token | API token, or OAuth device flow for open-source apps | API key, or a PIN flow; an `agent` name is required; **unconfirmed** | API key, or OAuth device flow; **unconfirmed** | API key |
| Subtitle lookup | yes | no | no | no | no |
| MP4 conversion | yes | streaming transcodes only | no; **unconfirmed** | no; **unconfirmed** | no; **unconfirmed** |
| Zip of several files | yes | no | no | yes (`zip/generate`); **unconfirmed** | yes, a zip link per torrent; **unconfirmed** |
| Pick files inside a torrent | yes (feature 070) | yes, required (`selectFiles`) | no; **unconfirmed** | no; **unconfirmed** | **unconfirmed** |
| Search | yes | no | no | **unconfirmed** | no; **unconfirmed** |
| Retry a failed transfer | yes | no; add again | `magnet/restart`; **unconfirmed** | **unconfirmed** | **unconfirmed** |
| Callback when a transfer is done | yes (`callback_url`) | no | no | no; **unconfirmed** | no; **unconfirmed** |
| Rate limits | yes; headers say when to retry, and the client obeys | 250 requests a minute; refused ones count | per second and per minute caps; **unconfirmed** | **unconfirmed** | per endpoint; **unconfirmed** |
| Link expiry | **unconfirmed** | **unconfirmed** | **unconfirmed** | **unconfirmed** | hours; **unconfirmed** |
| Links locked to an IP | **unconfirmed** | addresses can be refused (error 22); **unconfirmed** in detail | server and VPN addresses can be refused; **unconfirmed** | **unconfirmed** | **unconfirmed** |
| Auth on the download request | the token is added to Put.io hosts | none (the link carries it); **unconfirmed** | none; **unconfirmed** | none; **unconfirmed** | none (token in the link); **unconfirmed** |
| "Cached" instant transfers | no | yes | yes | yes | yes |

## Real-Debrid, checked

Source: the one-page API documentation at `https://api.real-debrid.com/` (sections named
below), read on 2026-11-29. Nothing was tried against an account; there is none.

| Subject | Status | What the documentation says (section) |
|---|---|---|
| Base URL, errors | confirmed | `https://api.real-debrid.com/rest/1.0/`. Errors are HTTP 4xx/5xx with JSON `error` and an optional integer `error_code` ("Implementation details") |
| Sign-in | confirmed, with more than the table had | `Authorization: Bearer <token>`. The token is the account's private API token or an OAuth2 access token. For open-source apps there is a device flow: `/oauth/v2/device/code?client_id=…&new_credentials=yes`, the user types a code at the `verification_url`, the app polls `/device/credentials` for a `client_id` and `client_secret` bound to that user, then `/token`. A public client id for open-source apps is given, with the scopes `unrestrict`, `torrents`, `downloads`, `user`. OAuth access tokens expire (`expires_in`) and are renewed with the `refresh_token`; the page does not say whether the private token expires ("Authentication", "Workflow for opensource apps") |
| Add by magnet | confirmed | `POST /torrents/addMagnet` (`magnet`, optional `host`); 201 with `{id, uri}` |
| Add by .torrent | corrected | `PUT /torrents/addTorrent` (a PUT with the file as the body, optional `host`); 201 with `{id, uri}` |
| File selection | confirmed | `POST /torrents/selectFiles/{id}` with `files` = comma-separated file ids or `all`; "to start it"; 204, or 202 when already done. A torrent waits in `waiting_files_selection` until then |
| Torrent list | confirmed | `GET /torrents`, paged (`offset` or `page`, `limit` up to 5000, default 100, total in `X-Total-Count`), `filter=active` |
| Torrent detail | confirmed | `GET /torrents/info/{id}`: `files` as `{id (int), path (starts with "/"), bytes, selected (0/1)}` and `links` as a list of host URLs |
| Which link is which file | **unconfirmed** | The page does not say how `links` lines up with `files` (one per selected file, in order, is what clients assume). The provider must not rely on the order alone: `unrestrict/link` returns `filename` and `filesize` to check against |
| Statuses | confirmed | `magnet_error`, `magnet_conversion`, `waiting_files_selection`, `queued`, `downloading`, `downloaded`, `error`, `virus`, `compressing`, `uploading`, `dead` |
| Id formats | confirmed | Torrent ids and download ids are strings; a file's id is an int that means something only inside its torrent; the user id is an int |
| Download link | confirmed | `POST /unrestrict/link` (`link`, optional `password`, `remote`) returns `{id, filename, mimeType, filesize, link, host, chunks, crc, download, streamable}`; `download` is the link to fetch. 503 when it cannot be made (dead link, limit reached, too many downloads, hoster not supported, ip not allowed) |
| Add by URL | confirmed | The same `unrestrict/link`; there is also `unrestrict/folder`. Not a transfer |
| Downloads list | confirmed | `GET /downloads`, paged like the torrent list; entries carry `id`, `filename`, `filesize`, `link`, `host`, `download`, `generated` (a date). `DELETE /downloads/delete/{id}` |
| Delete | confirmed | `DELETE /torrents/delete/{id}`, 204. No call deletes one file of a torrent |
| Account | confirmed | `GET /user`: `id`, `username`, `email`, `points`, `locale`, `avatar`, `type` (`premium` or `free`), `premium` (seconds left), `expiration` |
| Space | confirmed | No byte quota anywhere on the page. `GET /torrents/activeCount` returns `{nb, limit}`: active torrents and the most allowed |
| Rate limit | confirmed | 250 requests a minute; a refused request gets HTTP 429 and still counts, and hammering "will leave you blocked for undefined amount of time". Error codes 5 (slow down) and 34 (too many requests) |
| Link lifetime | **unconfirmed** | Not stated. A download entry has a `generated` date and nothing about an end |
| IP restrictions | partly confirmed | They exist: error code 22 "IP Address not allowed", "ip not allowed" among the 503 reasons, and the `remote` parameter ("dedicated servers and account sharing protections lifted"). Which addresses are refused, and whether a link works from another address than the one that asked, is not stated |
| Auth on the download request | **unconfirmed** | Not stated; the generated link is a plain URL |
| Retry a failed transfer | confirmed absent | No such call; add again |
| Callback, save folder, folders, search, subtitles, zip | confirmed absent | None on the page. `host` on an add picks a hoster, not a folder |
| MP4 conversion | confirmed | Only streaming: `GET /streaming/transcode/{id}` gives transcoding links for a download id |
| "Cached" check | **unconfirmed** | `GET /torrents/instantAvailability/{hash}` is on the page, but part of its entry is commented out and error code 37 is "Disabled endpoint". Do not build on it |
| Error codes | confirmed | Numeric `error_code` list. The ones a provider must tell apart: 8 bad token, 9 permission denied, 14 account locked, 20 not for free users, 21 too many active downloads, 22 IP not allowed, 23 traffic exhausted, 24 file unavailable, 29 torrent too big, 30 torrent file invalid, 33 torrent already active, 35 infringing file, 36 fair usage limit |

What the check changes:

- **Step 2 stands, and one part of it mattered more than expected.** With 250 requests a
  minute and every link costing an `unrestrict/link` call, a link per file at queue time
  would spend the allowance on links that then go unused. Step 2 asks for no link when
  queueing on such a provider.
- **A file's id on Real-Debrid has to be made up** from the torrent's id and the file's
  number in it, so it is text. That is the case for `RemoteId` holding text.
- **Lists are paged** (100 by default), so `list_transfers` has to page.
- **Sign-in** is either a pasted token or the device flow with a per-user client; the
  second means a token that expires and is renewed. A matter for the sign-in step.
- **"Delete after download"** can only delete a whole torrent, as the table said.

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
