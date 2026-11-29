## What leaves your machine

putio-sync talks to Put.io, to the Radarr, Sonarr, notification and plugin addresses you set,
and, if you leave the update check on, to GitHub Releases to look for a newer version. It has no
analytics unless you opt in to the usage stats below, and sends nothing about you or your files
anywhere else.

**Crash reports** are never sent by putio-sync. When it panics, it writes a file to
`crash-reports/` next to the config file (the 10 newest are kept): version, how it was
installed, OS and architecture, uptime, the thread, the panic message, a backtrace and the last
50 log lines (without their fields). Tokens, passwords and the home folder are masked the same
way the Logs page does, absolute paths become `<path>`, IP addresses `<ip>` (not `127.0.0.1`
or `::1`), long token-like strings `<redacted>`, and quoted text and file names in log lines
are blanked. Source-code locations in the backtrace stay. If it was killed with no chance to write one (out of memory, `SIGKILL`, a container
restart), the next start notes "stopped without a report".

The next time you open the web UI it says **putio-sync stopped unexpectedly** and shows the
whole report, so you can remove names and paths. **Report on GitHub** opens a prefilled new
issue on `devclinton/putio-sync` in your browser, where you review it and submit it from your own
GitHub account; **Copy report** copies the text, and **Dismiss** hides the notice. From a
terminal, use `putio-sync crash-report list`, `show ID` and `open ID`. The doctor warns about
an undismissed crash from the last 7 days. If the report is too long for a link it is cut and
the issue asks you to paste the copied one.

**Usage stats** are off until you turn them on in Settings, Advanced, Usage stats, or with
`putio-sync usage-stats enable`, and they need an endpoint address in `[usage_stats]` too:
nothing is sent while either is missing, and no address is built in. Once a day (with up to an
hour of random delay) putio-sync posts one small JSON document to that address, with no
cookies, no redirects and the same blocklist for private addresses as other outgoing calls:
a random install id, the version and install kind, OS and architecture, which features are
switched on (names only: Radarr, Sonarr, DLNA, hooks, the bundled plugins you enabled), a
bucketed files-per-day (`0`, `1-10`, `11-100`, `101-1000`, `1000+`) and a bucketed library
size (`<100GB`, `100GB-1TB`, `1-10TB`, `10TB+`), and how many crash reports are kept. It never
includes paths, file or folder names, hosts, tokens, user names or IP-derived data. The
Settings card and `putio-sync usage-stats show` print the exact document that would be sent;
**Reset id** makes a new random id. A failed send is not retried until the next day. The
optional Cloudflare Worker that receives it lives in `packaging/usage-stats-worker/`.
