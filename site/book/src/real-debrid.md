# Real-Debrid (experimental)

putio-sync can use a Real-Debrid account instead of a Put.io account. One install uses
one provider.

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
- Searching files by name
- Retrying a failed transfer, and clearing finished transfers from the list
- Disk space numbers: Real-Debrid has no storage quota, so used and free space show as 0

Also not there yet:

- The first-run setup wizard in the browser, and `putio-sync setup`, sign in to Put.io
  only. Use `putio-sync login`.
- Signing in with a code on Real-Debrid's website (their device sign-in). Only a pasted
  API token works.
- The one-shot commands that talk to Put.io (`list`, `download`, `delete`, `transfers`,
  `create`, `queue add`, `free-space`, `clean-empty`).
- Files that Real-Debrid already held before putio-sync added them are downloaded only if
  you chose their files on Real-Debrid yourself. putio-sync does not choose files for a
  torrent it did not add.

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
- **After a restart**, a torrent some of whose files were already downloaded is not
  deleted from Real-Debrid by putio-sync until all its files are downloaded again or you
  delete it there. Which files were done is not kept across a restart.
