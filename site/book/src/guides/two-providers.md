# Use Put.io and Real-Debrid together

> **Not yet tested on real hardware.** Real-Debrid support was written from Real-Debrid's
> API documentation and has been run against stand-in servers only. Nobody has used it
> with a real Real-Debrid account yet. Please report what you find.

**You'll need:** putio-sync set up and syncing from Put.io ([your first sync](first-sync.md)),
and a Real-Debrid account with premium.

**You'll end with:** one putio-sync that downloads from both accounts into the same
download directory, with Put.io as the default and Real-Debrid where you choose it.

## 1. Add Real-Debrid

Pick one of these:

- **In the web UI:** open **Settings › Providers**. On the Real-Debrid row, paste your API
  token from <https://real-debrid.com/apitoken> (sign in there first) and press **Sign in**.
- **With a code, in a terminal:** run the command below. It shows a short code; type it at
  the Real-Debrid address it prints.

  ```bash
  putio-sync login --provider real-debrid --device
  ```

- **With a token, in a terminal:** `putio-sync login --provider real-debrid`, and paste the
  token when asked.

The token is checked with Real-Debrid before it is saved. Put.io stays signed in and stays
the default.

## 2. Restart putio-sync

A new provider is picked up at startup. Restart the container or the service. After the
restart, **Settings › Providers** shows both as signed in.

## 3. Choose what goes to Real-Debrid

Without this step, everything new still goes to Put.io. Send some of it to Real-Debrid:

- **One transfer:** on the **Transfers** page, choose Real-Debrid in the add form.
- **A watch folder:** in the config file,

  ```toml
  [watch]
  provider = "real-debrid"
  ```

- **A Radarr or Sonarr category:** in the config file, for the category the app uses,

  ```toml
  [arr.categories.sonarr]
  provider = "real-debrid"
  ```

- **Everything:** press **Make default** on the Real-Debrid row in **Settings › Providers**,
  and restart.

The two config keys are read at startup, so restart after changing them.

## 4. Decide about the torrents already on Real-Debrid

Beside Put.io, putio-sync leaves alone the torrents you already had on Real-Debrid and
downloads only the ones it adds. To download every torrent on the account instead:

```toml
[providers.real-debrid]
existing = "download"
```

With **delete after download** on, `"download"` also deletes those torrents from
Real-Debrid once they are downloaded. See
[Torrents you already had](../real-debrid.md#torrents-you-already-had).

## 5. Check it

Add a small magnet link on the **Transfers** page with Real-Debrid chosen. The row shows a
Real-Debrid badge. When Real-Debrid finishes it, the next sync downloads it, and the
**Queue** and **History** pages show it beside your Put.io files.

## Good to know

- Run putio-sync from one place. Real-Debrid makes a download link for the address that
  asked for it; a VPN that changes address, or a second copy on the same account, can make
  downloads fail. See [Things to know](../real-debrid.md#things-to-know).
- If one provider cannot be reached, the other carries on, and a warning says so.
- Folders, moving, renaming and Put.io's extras work only on Put.io's files. See
  [What does not work](../real-debrid.md#what-does-not-work).
- To stop using Real-Debrid, press **Sign out** on its row and restart. Files already
  downloaded stay.
