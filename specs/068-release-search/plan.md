# Plan: 068 Release search

## Where the code lives

| Part | Place |
|---|---|
| `[search]` config, masking, validation | `putio-sync-core/src/search.rs` |
| Torznab parser | `putio-sync-precheck/src/search/parse.rs` |
| Torznab client, link resolution, the check | `putio-sync-precheck/src/search/mod.rs` |
| Routes `/search…` | `putio-sync-api/src/routes/search.rs` |
| Routes `/settings/search…` | `putio-sync-api/src/routes/system/search.rs` |
| Page, its words, settings card | `putio-sync-api/ui/pages/search.js`, `ui/search.js`, `ui/settings/search.js` |
| `putio-sync search` | `putio-sync-cli/src/commands/search.rs` |
| Doctor check | `putio-sync-doctor/src/checks/search.rs` |

The client sits in `putio-sync-precheck` because it needs that crate's guarded fetch
(`net_guard`, `fetch`), torrent parser and `Prechecker`, and because the lite CLI already
builds it. No new crate, so the Docker member list is unchanged.

## Dependencies

No new crate in the workspace. `putio-sync-precheck` gains `quick-xml` 0.42 and `chrono`,
both already in `Cargo.lock` at those versions through other members. quick-xml does not
resolve external entities or expand custom ones; the parser also refuses any document
with a DOCTYPE that declares entities.

## Decisions

- **The check is on demand, not per search.** A link result's files are only known after
  fetching its `.torrent`, which the indexer counts as a grab; fifty results would be
  fifty grabs. A magnet result needs a cache lookup each. So the page has a Check button
  per row and Add always checks.
- **Links stay on the server.** A Prowlarr download link carries the API key. The API
  returns an opaque id and `via` (`magnet`, `hash`, `link`, `other_host`, `none`).
- **Same origin only.** The download link in a feed is data from an indexer. Fetching
  whatever host it names would let a hostile indexer make putio-sync call any address on
  the LAN, so only the feed's scheme, host and port are fetched, redirects included.
  `net_guard::check_url` is called on every request, since an IP literal skips the DNS
  guard.
- **Restart behaviour.** Nothing in `[search]` is in `RESTART_ONLY`; the client is built
  per request from the live config. No background task exists.
- **Provider gates before fetching.** The folder gate is checked before the search server
  is asked; the upload gate once the link turned out to be a `.torrent`.
- **CLI lists only.** Adding from the CLI would need the provider client, the folder
  lookup and the release check wired a second time; the web UI has them.

## Tests

Parser fixtures (`putio-sync-precheck/tests/fixtures/torznab/`), client against mockito
(`putio-sync-precheck/tests/search.rs`), routes (`putio-sync-api/tests/search.rs`), node
tests (`putio-sync-api/tests/ui/search.test.mjs`), CLI (`putio-sync-cli/tests/search.rs`),
doctor (`putio-sync-doctor/tests/release_search.rs`). No test asks a real indexer or
tracker.
