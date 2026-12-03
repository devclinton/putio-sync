# Real-Debrid: the real-account checklist (T101)

Real-Debrid support was built from the API documentation and tested against a stand-in
server only. Someone with a premium Real-Debrid account runs this list before the
"experimental" label comes off. Each line says what to do, what should happen, and,
where it matters, which assumption it checks (069 plan, "Assumed, not confirmed").

Run it on one machine with a fixed address, beside a Put.io account, with
`RUST_LOG=putio_sync_client=debug` so the Real-Debrid calls show in the log. Record the
date, the putio-sync build and, for anything that fails, the log lines around it (tokens
are hidden in the log; check before sharing anyway).

Use small torrents: a few public-domain files are enough. Delete them from the account
afterwards.

## Sign-in

- [ ] **Pasted token.** `putio-sync login --provider real-debrid`, paste the token from
  real-debrid.com/apitoken. It is accepted and **Settings › Providers** shows Real-Debrid
  signed in after a restart.
- [ ] **Wrong token.** Paste a wrong one. It is refused with a clear message and nothing
  is saved.
- [ ] **Code sign-in.** `putio-sync login --provider real-debrid --device`. The code and
  address show, typing the code there signs in, and the config gains
  `[providers.real-debrid]` client id, secret and refresh token.
- [ ] **Renewal.** Leave the daemon running for more than an hour after a code sign-in.
  Downloads keep working, the log shows one renewal, and the config file holds the new
  token. Restart: it still works.
- [ ] **Revoked app.** Revoke putio-sync on Real-Debrid's site. The next request fails
  with a message that says to sign in again (record exactly what Real-Debrid answered).
- [ ] **Wizard.** On a fresh install with `[provider] name = "real-debrid"`, the wizard's
  **Link with Real-Debrid** signs in.

## Adding and downloading

- [ ] **Magnet.** Add a magnet on the **Transfers** page with Real-Debrid chosen. It shows
  with a Real-Debrid badge, its files are chosen on Real-Debrid without you doing it, and
  it is downloaded when done. (Checks: adding answers 201, `selectFiles` 202 or 204.)
- [ ] **`.torrent`.** The same with a `.torrent` upload, and with a `.torrent` dropped in a
  watch folder that has `[watch] provider = "real-debrid"`.
- [ ] **Multi-file torrent.** One with 5+ files in subfolders. Every file lands under its
  own path with the right size, and none is refused for a name or size mismatch.
  (Checks: links come in the order of the chosen files.)
- [ ] **Packed torrent.** If Real-Debrid packs a torrent into one archive (it does for
  some with many small files), record what putio-sync does. (Checks: an archive has one
  link; expected: the file is refused, not saved wrongly.)
- [ ] **Already held.** Add the same magnet again. It is not added twice.
- [ ] **No token on the download host.** Downloads start without a 401 or 403.
- [ ] **Search.** Search for a word in a finished torrent's file name. It is found, along
  with Put.io results.

## Links and addresses

- [ ] **Link that runs out.** Start a large download, pause it for longer than the link
  lives (try an hour, then a day), and resume. It carries on, asking for one new link if
  the old one answers 410 or 404. Record how long a link lasted.
- [ ] **Address change.** With a download running, change the machine's public address
  (switch a VPN on or off). Record what Real-Debrid answers and whether the next attempt
  works. Do this once only: Real-Debrid limits addresses per account.

## Deleting and retrying

- [ ] **Delete after download.** With delete after download on, a multi-file torrent is
  deleted from Real-Debrid only after its last file is downloaded.
- [ ] **Across a restart.** Restart the daemon halfway through a multi-file torrent. After
  the restart the remaining files download, and the torrent is deleted once they finish.
- [ ] **Cancel.** Cancel an unfinished torrent: it goes from Real-Debrid. Cancelling a
  finished one is refused.
- [ ] **Retry.** Find or make a failed torrent (a dead magnet that Real-Debrid gives up
  on). Retry: it is deleted and added again with a new id.

## Existing torrents

- [ ] **Ignore (beside Put.io).** Add a torrent on real-debrid.com yourself. putio-sync
  does not list it or download it.
- [ ] **Download.** Set `existing = "download"` and restart. That torrent is listed and,
  if its files are chosen, downloaded.

## Radarr and Sonarr

- [ ] **Grab and import.** With `[arr.categories.<category>] provider = "real-debrid"`,
  let Radarr or Sonarr grab a release. It goes to Real-Debrid, lands in
  `<download directory>/<category>/<name>` and is imported.
- [ ] **Remove with data.** Removing the finished item in Radarr or Sonarr with its data
  deletes the torrent from Real-Debrid.

## Limits and answers

- [ ] **A large account.** With 200+ torrents on the account (or the most you have), the
  daemon lists them without rate-limit errors, and the log shows paging stopping at the
  end. (Checks: `X-Total-Count` gives the number of torrents; the 240-a-minute limiter.)
- [ ] **Empty account.** With no torrents, the list is empty and nothing errors. (Checks:
  an empty list answers 204.)
- [ ] **No premium.** If you can, with an account whose premium ran out: adding is
  refused, the file fails once and is not retried. Record the error code.
- [ ] **Account page.** **Settings › Providers** shows the torrents running against the
  limit and the premium days left, matching real-debrid.com.

## When it is all ticked

Drop "experimental" from the docs (`real-debrid.md`, the guide, the README) and note any
answer that differed from the documented one in the 069 plan's assumptions table.
