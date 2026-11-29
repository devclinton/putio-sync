# Tasks: Short README and a generated config reference (065)

## Phase 1: README split

- [x] T001 Move each README section into the chapter that included it; rewrite links
- [x] T002 Cut the README to the overview, a Documentation table with the old anchors,
  and License
- [x] T003 `repolinks.py`: links relative to the chapter, `README.md#x` to its page
- [x] T004 Re-point README links in `EVENTS.md`, `INSTALLATION.md`, `PLUGINS.md`,
  `config.example.toml`, code comments and the web UI's path-mapping help
- [x] T005 `docs_toml.rs` lints the TOML blocks of every docs page
- [x] T006 Compare the built book before and after; link check

## Phase 2: Config reference

- [x] T007 `config_reference.rs`: parse the sources, walk from `Config`
- [x] T008 Defaults from `Default`, restart from `needs_restart`, environment table
- [x] T009 Checks: page is current, every setting described, every key of the default
  config covered, every `PUTIO_SYNC_*` variable accounted for
- [x] T010 Generate `config-reference.md`; add it to `SUMMARY.md`
- [x] T011 `make config-reference` and `make config-reference-check`

## Phase 3: Docs

- [x] T012 CHANGELOG, ROADMAP, Development page, TESTING checklist
