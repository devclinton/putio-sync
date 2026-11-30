## Release search

A search box in the web UI that finds releases through **your own Prowlarr or Jackett**
and adds a result to your account in one click. putio-sync holds no indexers and no
indexer accounts: it keeps one address and one API key, those of your search server, and
asks that server's Torznab feed.

It is off until a server is set. With no `[search] url`, there is no Release search page,
no route does any work and nothing is sent anywhere.

### Set it up

In the web UI: **Settings › Integrations › Release search**. Choose Prowlarr or Jackett,
paste the Torznab feed address and the API key, press **Test server**, then **Save**. The
change applies at once; no restart is needed. A **Release search** link then appears in
the navigation.

Or in the config file:

```toml
[search]
kind = "prowlarr"
url = "http://prowlarr.lan:9696/1/api"
api_key = "your-prowlarr-api-key"
```

| Server | Feed address |
|---|---|
| Prowlarr | `http://<host>:9696/<indexer id>/api` — one indexer per feed. The id is in the indexer's Torznab URL in Prowlarr. |
| Jackett | `http://<host>:9117/api/v2.0/indexers/all/results/torznab` — every indexer, or put an indexer's name in place of `all`. |

Leave the API key out of the address: it has its own setting, which is kept secret. An
address with `apikey=` in it is refused. `PUTIO_SYNC_SEARCH_API_KEY` overrides `api_key`.
`timeout_secs` (15) is how long the server may take, and `limit` (50, at most 100) how
many results a search shows. All of `[search]` is read on each search, so every key
applies without a restart.

### Search and add

Type a release name and press **Search**. Each result shows its size, seeders and peers,
age and indexer.

- **Check** runs the [release check](release-check.md) on that one result and shows
  **Passed**, **Rejected** with the reason, **Unknown** or **Check is off**. The check is
  asked per result, not for the whole list: for a result that only has a download link it
  has to fetch the `.torrent`, which your indexer counts as a download, and for a magnet
  link it asks the cache set under `[precheck]` (when `magnet_lookup` is on). A magnet
  link whose files no cache knows is **Unknown**: only its name could be checked.
- **Add** always runs the same check first. A rejected result is not added; the page asks
  whether to add it anyway. With `[precheck] dry_run = true` it is added and the verdict
  is shown.
- **Save into** chooses the folder, from your top-level folders. It is shown only where
  the provider can save into a folder.

How a result is added depends on what the indexer gave:

| The result has | What Add does |
|---|---|
| A magnet link | Adds the magnet link. |
| An info hash only | Builds a magnet link from the hash and adds it. |
| A download link on your search server | putio-sync fetches it from your server. If the server redirects to a magnet link, that is added; otherwise the `.torrent` file is uploaded. |
| A download link on another host | Nothing: it is not fetched, and the result has no Add button. |

With **Real-Debrid** (experimental) magnet links and info hashes work. A `.torrent` file
cannot be uploaded and there are no folders, so a link result that does not redirect to a
magnet link is refused with a message that says so.

### What goes where

- Your searches go to your search server and nowhere else. What that server sends on to
  its indexers is up to it.
- The API key is sent to the search server only. It is never sent to Put.io or
  Real-Debrid, and your Put.io or Real-Debrid token is never sent to the search server.
- Download links never reach your browser. Prowlarr's links carry its API key, so the web
  UI and `--json` name a result by an opaque id and say only how it would be added.
- The key is masked in the web UI, the API, the settings export and the logs, and
  addresses are logged without their path or query. The config file keeps its `0600`
  permissions.
- putio-sync only fetches a download link from the same scheme, host and port as the feed
  address, follows redirects only within it (or to a magnet link), reads at most 5 MiB of
  feed and 10 MiB of `.torrent`, and waits `timeout_secs` at most. The feed is parsed
  without expanding XML entities.
- A search is limited to 20 a minute and fetches to 60 a minute; past that the API
  answers `429`.

### Command line

```bash
putio-sync search <QUERY>... [--limit <N>] [--json]
```

Lists the results as a table, or as JSON with `--json`. The command does not add
anything: use the web UI, where the release check runs before a result is added.

### Doctor

The **Release search** check asks the server for its capabilities (`t=caps`) and reports
a problem when it cannot be reached, refuses the key or does not answer as a Torznab
feed. It is skipped, and sends nothing, when no server is set.

### API

All under `/api/v1`, with the same sign-in as the rest of the API.

| Route | What it does |
|---|---|
| `GET /search/status` | `{enabled}`, and when on the server kind, its address without path, the limit and whether the release check is on |
| `GET /search?q=<words>&cat=<ids>` | Results: `id`, `title`, `size`, `seeders`, `leechers`, `published`, `indexer`, `via`, `addable`. `q` is 1 to 200 characters; `cat` is up to 20 Torznab category ids. `404` when release search is off |
| `POST /search/check` | `{id, parent_id?}` → the release check of that result: `verdict`, `reason`, `lookup`, `dry_run` |
| `POST /search/add` | `{id, parent_id?, force?}` → adds it and returns the transfer. `422` when the release check rejects it and `force` is not set |
| `GET`, `PUT /settings/search`, `POST /settings/search/preview`, `POST /settings/search/test` | The settings card: read (key masked), save, preview a save, and test a server |

Result ids last 15 minutes and stop working when the feed address changes; search again
after that.
