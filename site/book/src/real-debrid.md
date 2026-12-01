# Real-Debrid (experimental)

putio-sync can use a Real-Debrid account instead of a Put.io account, or beside one
(see [Put.io and Real-Debrid together](#putio-and-real-debrid-together)).

> **Not tested against a real account.** This provider was written from Real-Debrid's
> public API documentation and tested against a stand-in server only. Nobody has run it
> with a real Real-Debrid account yet. Expect things that do not work, keep your own copy
> of anything you cannot lose, and please report what you find.

## Set it up

1. Get your API token from <https://real-debrid.com/apitoken> (sign in first).
2. Name the provider in the config file:

   ```toml
   [provider]
   name = "real-debrid"
   ```

3. Run `putio-sync login` and paste the token when asked. The token is checked with one
   call to Real-Debrid and saved as `[auth] token`, the same place and the same file
   permissions (owner only) as a Put.io token. It is not shown on screen, and it is
   hidden in logs, crash reports and `putio-sync config show`.
4. Start it with `putio-sync daemon` (or `putio-sync server --download`).

The provider is read once at startup. To go back to Put.io, remove the `[provider]`
section, run `putio-sync login` again and restart.

### Signing in with a code instead

`putio-sync login --device` signs in without copying a token: it shows a short code, you
type it at the Real-Debrid address it prints, and putio-sync receives a token. The
first-run wizard in the browser offers the same as "Link with Real-Debrid".

A token from this sign-in runs out after about an hour. putio-sync renews it a few
minutes before that, and again if Real-Debrid refuses it, and saves the new one to the
config file. What renews it (a client id, a client secret and a refresh token made for
your install) is kept in `[providers.real-debrid]`, hidden the same way as a token. The
daemon needs to be able to write the config file for the renewed token to survive a
restart; if it cannot, it logs a warning and keeps working until it stops.

Pasting an API token again (`putio-sync login` without `--device`) replaces a code
sign-in and removes what renewed it.

Like the rest of Real-Debrid support, this was written from Real-Debrid's API
documentation and has not been run against a real account.

## Put.io and Real-Debrid together

One install can download from both accounts at once. Put.io stays the default provider,
signed in as before. Add Real-Debrid with:

```bash
putio-sync login --provider real-debrid
```

It asks for your Real-Debrid API token (from <https://real-debrid.com/apitoken>), checks
it with one call to Real-Debrid and saves it. That is the same as writing this in the
config file yourself:

```toml
[providers.real-debrid]
token = "your Real-Debrid API token"
```

`putio-sync login --provider real-debrid --device` signs in with a code instead (see
[above](#signing-in-with-a-code-instead)). With Real-Debrid as the default provider,
`putio-sync login --provider putio` adds Put.io beside it the same way.

Restart after adding a provider or switching one off. A changed token alone is used by
the running daemon from its next request. `enabled = false` in that section switches the
provider off without removing the token. The token is hidden in logs, crash reports and
`putio-sync config show`, is not sent by the settings API and is left out of a settings
export. With no `[providers.*]` section nothing changes for a Put.io install.

### In the web UI

**Settings › Providers** lists Put.io and Real-Debrid, with where each stands:

- **Sign in** with a pasted API token. The token is checked with the provider first,
  then saved to the config file the same way `putio-sync login` saves it; it is never
  shown again. A new token for a provider in use is used at once.
- **Make default** sends new transfers, watch folders, Radarr and Sonarr to that
  provider. Both stay signed in.
- **Sign out** removes the token of a provider that is not the default one and switches
  it off. Watch folders and categories sent to it go to the default provider again.
- How much of each account is in use. Real-Debrid has no storage quota, so it shows the
  torrents running (of its limit) and the premium days left instead.

Adding a provider, signing out and changing the default take effect after a restart, and
the card says so. Signing in with a code is not on the card yet: use
`putio-sync login --provider real-debrid --device`.

With both in use, the Transfers, Put.io, Active and Queue pages mark each row with its
provider. The Transfers page can show one provider's transfers, and its add form has a
choice of provider (the default one is chosen to start with). Retry and Re-add show only
on rows whose provider can do them.

With both in use:

- One queue and one history hold the files of both. Each file is downloaded from the
  provider that holds it, with that provider's token and nobody else's.
- A provider that cannot be reached is skipped with a warning, and the other carries on.
  Its transfers show as they were when it last answered.
- What you can do to a file or a transfer is decided by the provider that holds it:
  clearing finished transfers works for Put.io's and answers `501` for Real-Debrid's.
- New transfers, watch folders, Radarr and Sonarr go to the default provider (Put.io)
  unless you say otherwise. See [Choosing the provider](#choosing-the-provider).
- Search asks both and lists what each holds. Clearing finished transfers acts on Put.io
  only.
- `GET /status` lists every provider under `providers`; `provider` is the default one.
- `putio-sync daemon` syncs both. `putio-sync server --download` does too, with the same
  sync the daemon uses.

This too has only been run against stand-in servers.

### Choosing the provider

- **Watch folders.** `provider` under `[watch]` names the provider that `.torrent` and
  `.magnet` files dropped in the watch folders are added to:

  ```toml
  [watch]
  provider = "real-debrid"
  ```

- **Radarr and Sonarr.** A category can be sent to a provider. Releases of every other
  category go to the default one:

  ```toml
  [arr.categories.sonarr]
  provider = "real-debrid"
  ```

- **The API.** `POST /putio/transfers` and `POST /search/add` take `"provider": "…"`.
  Without it, a transfer saved into a folder goes to the provider that holds the folder,
  and any other to the default provider. `GET /putio/transfers?provider=…` lists one
  provider's transfers, and with several providers each transfer in the list carries a
  `provider` field.

Each name must be a provider in use, or the config is refused at startup (the API
answers `400`). The two config keys are read at startup. The add form on the Transfers
page has the same choice.

## What works

- Adding a torrent by magnet link or from a `.torrent` file, from the web UI or the API.
  Every file of a torrent putio-sync added is chosen for download on Real-Debrid.
- Watch folders: a `.torrent` or `.magnet` file dropped in a watch folder is added to
  Real-Debrid. The Put.io folder set for the watch (`parent_folder_id`) is not used,
  because Real-Debrid has no folders.
- Waiting for Real-Debrid to finish, then downloading each file to your download
  directory, with the usual queue, workers, retries, speed limits and history.
- Deleting the torrent from Real-Debrid after its files are downloaded, where your
  settings delete after download. Real-Debrid deletes a whole torrent, not one file, so
  the torrent goes when the last of its files is done.
- Cancelling a torrent that has not finished.
- `putio-sync status` and `GET /status`, which name the provider and what it can do.
- `putio-sync daemon`, the command a NAS or a container runs. The jobs Real-Debrid has
  no use for (empty-folder cleanup, MP4 conversion, organising, Put.io's
  subtitle lookup, the media server's cloud folder) are not started, and the log says so
  once each at startup. A new `[auth] token` in the config file is used from the next
  request, without a restart.

- Radarr and Sonarr, set up as for Put.io. Real-Debrid has no folders, so nothing is
  made there for a category: the category only decides the folder on disk, and the files
  land in `<download directory>/<category>/<name>`, where Radarr and Sonarr look for
  them. A release Real-Debrid already holds is not added twice (magnet links with a hex
  hash; a `.torrent` Real-Debrid already holds is refused by Real-Debrid). Removing a
  finished item from Radarr or Sonarr with its data deletes the torrent from Real-Debrid.

## What does not work

Real-Debrid has no folders and no equivalent for several Put.io features. These are
switched off, and each says so (the web UI greys the control out, the API answers `501`,
a command says it is not available):

- Folders: browsing, making, removing, choosing a folder for a transfer, folder rules
  that depend on Put.io folders, empty-folder cleanup
- Moving and renaming files
- Put.io's subtitle lookup and MP4 conversion
- Clearing finished transfers from the list
- Disk space numbers: Real-Debrid has no storage quota, so used and free space show as 0

Also not there yet:

- `putio-sync setup` (the setup in the terminal) signs in to Put.io only. Use
  `putio-sync login`, or the setup wizard in the browser.
- The setup wizard sets up one provider, the one the config names. A second provider is
  added with `putio-sync login --provider`.
- `files clean-empty`. The other one-shot commands work with
  Real-Debrid: see [Choosing the provider](commands.md#choosing-the-provider).
- With `existing = "download"`, a torrent putio-sync did not add is downloaded only if you
  chose its files on Real-Debrid yourself. putio-sync does not choose files for it.

## Retry and search

- **Retry** a failed torrent (Retry on the Transfers page, `POST
  /putio/transfers/{id}/retry`, or `putio-sync transfers retry rd:…`): Real-Debrid has no
  retry of its own, so putio-sync deletes the failed torrent and adds it again from its
  hash. The new torrent has a new id (`transfers retry` prints it). Only a torrent that
  failed is retried. If adding it again fails, the error says so and gives the magnet
  link to add by hand, because the failed torrent is already gone. Re-add stays Put.io's.
- **Search** (the search box, `GET /putio/files/search`) looks through the names of the
  finished torrents, their folders and their chosen files, with one list of your
  torrents and no request per file. Every word must match, in any case.

## Torrents you already had

Your Real-Debrid account may hold torrents you added yourself, or that another tool
added. `existing` says what putio-sync does with them:

```toml
[providers.real-debrid]
existing = "ignore"   # or "download"
```

- `"ignore"` lists and downloads only the torrents putio-sync added. This is the default
  when Real-Debrid runs beside Put.io.
- `"download"` lists and downloads every torrent of the account. This is the default when
  Real-Debrid is the only provider.

putio-sync keeps the torrents it added, and which of their files are already downloaded,
in its database, so a restart loses neither. A torrent you add on Real-Debrid yourself
counts as putio-sync's once you ask putio-sync to add the same one. The commands that do
not open the database (all one-shot commands except `download`) show every torrent.

## Things to know

- **Your IP address.** Real-Debrid makes a download link for the address that asked for
  it, and limits how many addresses use an account. putio-sync asks for the link and
  downloads from the same machine, so run it from one place. A VPN that changes address
  between the two steps, or a second copy running elsewhere on the same account, can make
  downloads fail or put the account at risk under Real-Debrid's rules.
- **Links run out.** A download link is asked for when a download starts and again on
  each retry. If Real-Debrid's download server says the link is gone (`410` or `404`),
  one new link is asked for in the same attempt.
- **Errors that will not pass** (for example a torrent Real-Debrid refuses, or an account
  without premium) mark the file as failed and are not retried. Busy and rate-limit
  answers are waited out; putio-sync keeps under Real-Debrid's limit of 250 requests a
  minute.
- **After a restart**, files already downloaded still count: a torrent is deleted from
  Real-Debrid once its last file is downloaded, as before the restart.
