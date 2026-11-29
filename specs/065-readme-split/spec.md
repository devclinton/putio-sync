# Feature 065: Short README and a generated config reference

**Roadmap**: 065 · **Status**: built

## Problem

The README had grown to 3,421 lines: install steps, every config key, the metrics and
API tables and the internals in one file. Nobody reads it top to bottom, the docs site
was the same text cut into pages by `{{#include}}`, and the config tables were written
by hand, so a new setting was documented only if someone remembered.

## What it does

- **A one-page README**: what putio-sync is, how to install it, a quick start, and a
  table of links to the docs.
- **The manual in the docs book**: each README section is now the docs page that used
  to include it, under the same file name and with the same headings.
- **A config reference generated from the code**: every setting with its type, default,
  environment variable and whether a change applies live or needs a restart.
- **A check**: the tests fail when the generated page no longer matches the code.

## User stories

- **US1** I open the repository and can tell what putio-sync is and how to install it
  without scrolling.
- **US2** A link I saved into the old README (`README.md#metrics`) still lands on an
  entry that takes me to the page.
- **US3** A link from the web UI's help or from a docs page in my language still opens
  the same page and heading, with the same translated text.
- **US4** I look up a setting and see its default, the variable that overrides it and
  whether I must restart.
- **US5** As a contributor, I add a setting and CI tells me the reference is stale
  until I regenerate it; a setting without a doc comment fails too.

## Requirements

- **FR1** Nothing is lost: the text of every docs page is the same before and after,
  apart from the introduction's pointer to the manual.
- **FR2** Page file names and heading ids do not change, so
  `…/docs/<page>.html#<heading>` links keep working.
- **FR3** The README keeps an anchor for every old top-level section.
- **FR4** References to README sections from the code, the UI, the tests, other root
  documents and the site tooling point at the new pages.
- **FR5** The reference lists every key serde reads from `config.toml`, including
  nested and repeated tables, with the description taken from the field's doc comment.
- **FR6** Defaults come from the `Default` implementations, never typed by hand, and
  do not depend on the machine that generates the page.
- **FR7** "Restart" comes from `putio_sync_core::restart::needs_restart`.
- **FR8** Every `PUTIO_SYNC_*` variable in the sources is either tied to a setting,
  listed as another input, or named as not an input; a new one fails the test.
- **FR9** TOML examples in the docs pages are still checked for unknown keys.

## Out of scope

- Translating the new page or re-translating moved pages (the catalogs are keyed by
  the text, so moved text keeps its translation; the config reference stays English).
- Redirects for sub-heading anchors of the old README (`README.md#http-api`): GitHub
  cannot redirect, and only the top-level sections get an entry.
- Rewriting the descriptions: they are the doc comments as they are.
