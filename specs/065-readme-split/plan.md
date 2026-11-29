# Plan: Short README and a generated config reference (065)

## Where things go

- `README.md`: the `overview` region (still included by `site/book/src/introduction.md`),
  a Documentation table with `<a id="…">` for each old section, License.
- `site/book/src/*.md`: the 23 chapters that were one `{{#include ../../../README.md:x}}`
  line now hold the text. Links between sections became links between pages; links to
  repository files are relative to the chapter (`../../../PLUGINS.md`).
- `site/tools/repolinks.py`: resolves a chapter's relative links from the chapter's own
  folder; maps `README.md#x` to the page that owns the heading; links to files outside
  the book become GitHub links. Guides that link to chapters now get page links too.
- `putio-sync-core/tests/config_reference.rs`: the generator and its checks.
- `site/book/src/config-reference.md`: the generated page, listed in `SUMMARY.md`
  after Configuration.
- `putio-sync-core/tests/docs_toml.rs`: lints the TOML blocks of the README and of
  every page under `site/book/src`.
- `Makefile`: `config-reference` (rewrite) and `config-reference-check`.

## How the reference is built

1. `syn` parses every file under `putio-sync-core/src` and indexes structs and enums by
   name and file.
2. A walk from `Config` follows field types: a struct is a table, `Vec<struct>` a
   repeated table (`[[a.b]]`), a map of structs a named table (`[a.b.<name>]`),
   everything else a row. serde's `rename`, `rename_all`, `flatten` and `skip` are
   honoured; a unit enum lists its values.
3. Defaults: `Config::default()` serialized to TOML, plus the `Default` of each section
   serde leaves out while it is empty. A key with no known default stops the generator.
4. Environment: a table in the test, checked against the sources.
5. Applies: `restart::needs_restart(section, key)`.

## Decisions

- **A test, not a script or a binary.** The repository already does generate-and-check
  this way (`UPDATE_I18N=1 cargo test … --test i18n_catalog`), and `cargo test
  --all-features` in `scripts/ci-local.sh` and in CI then runs the check with no new
  step to forget.
- **Read the sources with `syn`** (a dev-dependency already in the lock file) instead
  of adding a schema derive to 40 structs: doc comments are only in the source, and the
  shipped crates gain nothing.
- **Move the text into the existing chapter files** instead of new pages: in-app help
  links (`docs/<page>.html#id`) and the 34 docs translations keep working untouched.
- **Environment variables are a hand-kept table with a guard.** They are read in a
  dozen places with no common shape; the guard turns "forgot to document it" into a
  failing test.
- **Home folder as `~`** in defaults, so the page is the same on every machine.
