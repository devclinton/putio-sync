# Feature 068: Release search through Prowlarr or Jackett

**Roadmap**: 068 · **Status**: built

## Problem

To get a release into Put.io, a user finds it somewhere else, copies a magnet link and
pastes it into Transfers. People who run Prowlarr or Jackett already have a search over
their own indexers; putio-sync could ask it. The watchlists of 062 need a release search
before they can work at all.

## What it does

A **Release search** page asks the Torznab feed of the user's own Prowlarr or Jackett and
lists the results with size, seeders and peers, age and indexer. **Check** runs the 042
release check on one result; **Add** runs it and then adds the result, into a chosen
folder where the provider has folders. putio-sync holds no indexers: `[search]` is one
feed address and one API key. With no address, the feature does not exist: no page, no
work in any route, nothing sent.

## User stories

- **US1** Set my Prowlarr or Jackett feed and key, test them, and search from the web UI.
- **US2** See size, seeders, age and indexer for each result, and the release check's
  verdict before anything is added.
- **US3** Add a result in one click, into the folder I choose.
- **US4** Search from the command line, as a table or JSON.
- **US5** Have the doctor tell me when the search server stops answering.

## Requirements

- **FR-001** `[search]`: `kind` (`prowlarr` | `jackett`), `url`, `api_key`,
  `timeout_secs` (1–120, default 15), `limit` (1–100, default 50). Empty `url` is off.
  `PUTIO_SYNC_SEARCH_API_KEY` overrides the key. Every key applies without a restart.
- **FR-002** The key is a secret: masked in the API, the settings export and `Debug`,
  given to the log redactor, never in an error message, and sent only to the feed's
  origin. A masked key in a save keeps the stored key only for the same origin. An
  address with `apikey=`, a user name, a password or a fragment is refused.
- **FR-003** `t=caps` tests the server; `t=search` with `q`, `limit` and optional `cat`
  searches. Both feed shapes work: Prowlarr `/{id}/api`, Jackett
  `/api/v2.0/indexers/{name}/results/torznab`.
- **FR-004** The feed is parsed with quick-xml, with no DTD or entity expansion (a
  document that declares entities is refused), a depth limit, a 5 MiB body cap, an item
  cap of `limit`, and a timeout. Missing fields are absent, not errors.
- **FR-005** From each item: title, size, seeders, peers, publish date, indexer, info
  hash, magnet link, download link.
- **FR-006** Adding prefers the magnet link, then a magnet built from the info hash, then
  the download link. A link is fetched only from the feed's origin; a redirect is
  followed only within that origin or to a `magnet:` URI (5 hops at most); a `.torrent`
  body is capped at 10 MiB and must be a bencoded dictionary. A link on another host is
  never fetched and such a result cannot be added.
- **FR-007** The provider token is never sent to the search server, and the search key
  never to the provider: the two use separate HTTP clients with no default headers.
- **FR-008** `.torrent` upload needs the provider's `upload` capability and a folder its
  `save_into_folder`; without them the route answers 501 with the provider's sentence.
- **FR-009** The release check is on demand: `POST /search/check` for one result, and
  always inside `POST /search/add`. A rejection stops the add (422) unless `force` or
  `[precheck] dry_run`. A magnet link no cache knows is "unknown" and does not block.
- **FR-010** Results reach the browser with an opaque id (`<token>.<index>`), never with
  a link. Ids live 15 minutes, 32 searches are kept, and an id is tied to the feed
  address.
- **FR-011** Routes are authenticated like the rest of the API. `q` is 1–200 characters,
  `cat` up to 20 ids. Searches are limited to 20 a minute and fetches to 60 a minute per
  feed (429 with `Retry-After`).
- **FR-012** The web UI page and settings card work by keyboard and screen reader, at
  phone width and in right-to-left languages; the navigation link is hidden until a
  server is set.
- **FR-013** `putio-sync search <query>` lists results (`--json`); it prints no link and
  strips control characters from titles.
- **FR-014** The doctor's Release search check asks `t=caps`; skipped when off.

## Out of scope

- Checking every result of a search at once (see plan: it would fetch every `.torrent`).
- Adding from the command line (`--add`).
- Choosing a folder below the top level.
- Category pickers, sorting and filtering of results, saved searches, RSS.
- The watchlists of 062.
