## Release check

Some releases are fakes: a "movie" that is only an `.exe`, or a password-protected `.7z` that
asks you to visit a site for the key. putio-sync reads a release's file list before it
reaches Put.io and rejects it when no file is a wanted type of at least `min_size_mb`
(50 MB by default). It is on by default; configure it under `[precheck]` (see
`config.example.toml`) or in Settings › Rules and filters › Release check.

### What is checked, and where

| Source | How the file list is read | A fake |
|---|---|---|
| Radarr/Sonarr `.torrent` or URL | From the .torrent itself | Fails with the reason in the app's queue, and is blocklisted with `[[arr.servers]]`. No Put.io transfer is made |
| Radarr/Sonarr magnet | The .torrent is looked up in the `caches` by info hash | As above |
| Magnet not in a cache | Put.io fetches it; its files are checked on Put.io before any download | Deleted from Put.io and failed "(checked on Put.io)" |
| Watch-folder `.torrent` / `.magnet` | As above | Not uploaded; renamed `<file>.rejected` |

The wanted types are those of the folder rule ([Folder Rules](advanced.md#folder-rules)) with an allow
list on the release's Put.io folder: the category's folder for Radarr/Sonarr, the upload
folder for a watch folder. Without one, video. `allow_archives` counts archives as wanted.
Each category and watch folder can turn the check off or change the size and archive
settings (`[precheck.categories.<name>]`, `[precheck.watch."<path>"]`); the Settings card
lists what applies to each.

A magnet whose file list no cache has yet is held, not sent: a cache often has it a minute
or two later. The first ask is cut short (`first_lookup_secs`, 3 s) so Radarr/Sonarr get
their answer fast, then the caches are asked again every `hold_retry_secs` (30 s) for up to
`hold_magnet_secs` (300 s). Found, it is checked like any other release; still missing, it
goes to Put.io unchecked and is checked there. A held magnet shows as queued in the *arr and
under "Waiting for a file list" on the Queue page, and a watch-folder `.magnet` stays in its
folder until then. Holding delays only magnets the caches miss, asks the same caches and
contacts nothing new. `hold_magnet_secs = 0` turns it off. Stats shows how holds ended.

`dry_run = true` checks, logs and counts, but rejects and deletes nothing: a good way to
try it first. Rejections show in History → Rejected and on the Stats page either way.

### Privacy

Only the 40-character info hash goes to a cache, never the release name, trackers or a
passkey. Set `magnet_lookup = false` to send nothing: magnets then go to Put.io and are
checked there. Logs, metrics and reports never hold a link, magnet or passkey; a tracker is
stored as its host name only.

### Flagging

A fake the check missed can be flagged from the Put.io, Queue or History pages, with a note.
For a Radarr/Sonarr item, the flag can also fail it, delete its files from Put.io and
blocklist it. A wrong rejection can be marked "Not fake" in History → Rejected. Any flag can
be undone, but a blocklist already sent stays. Stats sums up the reports and downloads them
as CSV or JSON, with file types, sizes and tracker hosts, to share without giving anything
away. Checks and reports older than 400 days are deleted.
