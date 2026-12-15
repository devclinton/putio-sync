# Feature Specification: Docs refresh and repeatable doc assets

**Feature Branch**: `075-docs-and-assets`

**Created**: 2026-12-15

**Status**: Draft

**Input**: User description: "075 Docs refresh and repeatable doc assets. Three parts, each shipped as its own small PR with a CHANGELOG entry. (1) Docs audit of README, INSTALLATION, the docs site, PLUGINS, EVENTS, TESTING, MAINTAINING, CHANGELOG, ROADMAP and packaging/STORES.md: list what is stale, missing or duplicated, and propose a structure before rewriting. (2) Repeatable screenshots: extend the feature 054 screenshot tool with one top-level command, a fixed clock and fake data, a manifest, and the setup wizard and Doctor screens. (3) Channel metadata: one source of truth and a per-channel script that regenerates that channel's files and prints a diff only, for GitHub Release notes, Snap, Homebrew, the project site and the Unraid, Umbrel, CasaOS and TrueNAS listings; dry-run files only for winget and Flathub; OCI labels and a README excerpt for Docker. Scripts never push, submit or open PRs."

## Summary

Three parts, shipped as three small PRs in this order:

1. **Docs audit**: a written list of stale, missing and duplicated docs, plus a proposed structure. The maintainer approves the structure before any rewriting starts.
2. **Repeatable screenshots**: one command makes every documented screenshot from fake data. A second run with no UI change changes no image.
3. **Channel metadata**: one source file holds the description, version, screenshot list and changelog excerpt. A script per channel rebuilds that channel's files from it and prints a diff. Nothing is pushed or submitted.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Know what the docs get wrong (Priority: P1)

The maintainer reads one audit report that lists, per topic, what is stale, missing or said in more than one place, with the file and section for each finding. The report ends with a proposed doc structure: which page owns each topic and what the README keeps.

**Why this priority**: every later rewrite and every store listing copies from these docs. Fixing the structure first stops the same text drifting in several places.

**Independent Test**: open the report and check that each listed topic (install per platform, config reference, hot reload, cloud providers, DLNA, troubleshooting) has a finding or an explicit "no issue", each with a file and section.

**Acceptance Scenarios**:

1. **Given** the current docs, **When** the audit is done, **Then** each finding names the file, the section, the kind (stale, missing, duplicated) and the fix proposed.
2. **Given** a finding marked stale, **When** the maintainer checks it, **Then** the report cites what makes it stale (a CHANGELOG entry, a config key, a command or a store status).
3. **Given** the proposed structure, **When** the maintainer approves it, **Then** the rewrite follows it, and each topic has one owning page that the others link to.
4. **Given** the structure is not approved yet, **When** the audit PR is opened, **Then** it changes no doc content other than adding the report.

---

### User Story 2 - Make every screenshot with one command (Priority: P2)

The maintainer runs one command on a Mac. It starts putio-sync with fake data (no Put.io account, no tokens), captures each documented screen and state, writes the images to a fixed folder with stable names, and writes a manifest. Running it again without a UI change leaves every image unchanged.

**Why this priority**: the site, the README and the store listings all reuse these images. Today a re-run changes images even when the UI did not, because the fake data follows the real clock, so the diffs are noise.

**Independent Test**: run the command twice in a row on a clean checkout. The second run reports no changed files.

**Acceptance Scenarios**:

1. **Given** a Mac with the documented tools, **When** the maintainer runs the command, **Then** it captures the six existing pages (status, active, transfers, Put.io, stats, settings), the setup wizard and the Doctor page, at desktop and phone sizes, in light and dark themes.
2. **Given** a run just finished, **When** the command runs again with no UI change, **Then** no image file changes.
3. **Given** a UI change to one page, **When** the command runs, **Then** only that page's images change.
4. **Given** the run finished, **When** the maintainer opens the manifest, **Then** each image is listed with the page, size, theme, the state it shows, and the docs pages and channels that use it.
5. **Given** a page fails to load, **When** the command runs, **Then** it stops with a message naming the page, and leaves the existing images as they were.
6. **Given** the captured images, **When** anyone looks at them, **Then** they show no real user, host, path, account, token or IP address.

---

### User Story 3 - Regenerate a channel's metadata (Priority: P3)

Before a release or a store update, the maintainer runs the script for one channel. It rebuilds that channel's metadata files (description, version, screenshots, changelog excerpt) from the one source file and prints a diff. The maintainer reviews the diff and commits it or submits it by hand.

**Why this priority**: the same description and version are copied by hand into about ten places today, and they drift. This only pays off after the docs and screenshots are right.

**Independent Test**: change the short description in the source file, run one channel's script, and check that the diff shows the change in that channel's files only.

**Acceptance Scenarios**:

1. **Given** the source file, **When** the maintainer runs a channel's script, **Then** it rewrites only that channel's files in the working tree and prints a diff of what changed.
2. **Given** nothing changed in the source, **When** the script runs, **Then** it prints that there is no change and exits successfully.
3. **Given** any channel script, **When** it runs, **Then** it does not push, tag, upload, submit, or open a pull request or issue anywhere.
4. **Given** winget or Flathub, **When** their script runs, **Then** it says the channel is on hold; winget writes its files only to a dry-run folder the repo ignores, and Flathub writes nothing and lists the fields a metainfo file would use.
5. **Given** the Docker channel, **When** its script runs, **Then** it produces the image labels (title, description, version, source, licence) and the README excerpt used on the image page.
6. **Given** a version argument, **When** the GitHub Release notes script runs, **Then** it prints that version's CHANGELOG section with the same wording the CHANGELOG has.
7. **Given** a "check" option, **When** any script runs with it, **Then** it changes no file and exits non-zero if the files are out of date.

---

### Edge Cases

- The source file names a screenshot that the manifest does not list: the script stops and names the missing image.
- The CHANGELOG has no section for the requested version: the release notes script stops with that message instead of printing an empty section.
- A required tool for screenshots is missing (browser, image converter, Rust toolchain): the command says which tool and how to install it, before starting anything.
- The screenshot port is in use: the command picks a free port or stops with a clear message; it never reuses a running putio-sync.
- A channel's files were edited by hand: the diff shows the overwrite, so the maintainer can carry the hand edit into the source.
- Fonts differ between two Macs: the images may differ by machine. The docs say which machine and setup produce the committed images.
- A store listing needs a value only a release has (an image digest): the script keeps the existing value or a marked placeholder and says so.

## Requirements *(mandatory)*

### Functional Requirements

**Docs audit**

- **FR-001**: The audit MUST cover README.md, INSTALLATION.md, the docs site pages, PLUGINS.md, EVENTS.md, TESTING.md, MAINTAINING.md, CHANGELOG.md, ROADMAP.md and packaging/STORES.md.
- **FR-002**: The audit MUST check these topics at least: install per platform, config reference, hot reload, cloud providers (Put.io and Real-Debrid), DLNA and the media server, and troubleshooting.
- **FR-003**: Each finding MUST name the file, the section, the kind (stale, missing, duplicated), the evidence and a proposed fix.
- **FR-004**: The audit MUST propose a doc structure that gives each topic one owning page, and says what the README keeps.
- **FR-005**: Rewriting MUST NOT start until the maintainer approves the structure.
- **FR-006**: Rewritten docs MUST follow the house style: short first, plain words, readable by someone skimming.
- **FR-007**: Install instructions MUST NOT tell users to use a channel that does not work yet (for example a winget ID that is not published), or MUST mark it as pending.

**Screenshots**

- **FR-010**: One command MUST capture all documented screenshots on macOS.
- **FR-011**: The command MUST use only fake data: no Put.io account, token, real path, host name or IP address.
- **FR-012**: The output MUST be repeatable: fixed window sizes, fixed theme, a fixed clock and fixed fake data, so that a second run with no UI change changes no file.
- **FR-013**: The command MUST capture the six existing pages, the setup wizard and the Doctor page, at desktop and phone sizes, in light and dark themes.
- **FR-014**: Image names MUST be stable and follow one pattern (page, size, theme), in one fixed folder.
- **FR-015**: The command MUST write a manifest listing each image: the page, size, theme, state shown, and the docs pages and channels that use it.
- **FR-016**: The command MUST fail without changing committed images if any page fails to capture.
- **FR-017**: The docs MUST say what running the command in CI would need (browser, fonts, toolchain, time), without adding the CI job.

**Channel metadata**

- **FR-020**: One source file MUST hold the shared listing text: name, short and long description, keywords, links, the "unofficial, not affiliated with Put.io" note, and the screenshot list by manifest name.
- **FR-021**: The version MUST come from the workspace version, and the changelog excerpt from CHANGELOG.md, not from the source file.
- **FR-022**: There MUST be one script per channel: GitHub Release notes, Snap, Homebrew, project site, Debian, Unraid, Umbrel, CasaOS, TrueNAS, Docker, winget and Flathub.
- **FR-023**: Each script MUST change only its own channel's files and print a diff of the change.
- **FR-024**: No script MAY push, tag, upload, submit, or open a pull request or issue.
- **FR-025**: The winget script MUST write only to an ignored dry-run folder; the Flathub script MUST write nothing. Both print that the channel is on hold.
- **FR-026**: The Docker script MUST produce the standard image labels and the README excerpt for the image page.
- **FR-027**: Each script MUST have a check option that changes nothing and fails when the channel's files are out of date.
- **FR-028**: One command MUST run every channel script in check mode, so the maintainer can see all drift at once.
- **FR-029**: The scripts MUST keep values only a release can supply (image digests, checksums) unless given, and say which were kept.

**Delivery**

- **FR-030**: Each part MUST ship as its own PR with a CHANGELOG entry, in the order audit, screenshots, channel scripts.
- **FR-031**: Commits and PRs MUST carry no AI tool attribution.

### Key Entities

- **Audit report**: findings (file, section, kind, evidence, fix) plus the proposed structure.
- **Screenshot**: one image of one page in one state, size and theme, with a stable name.
- **Screenshot manifest**: the list of screenshots, the state each shows and where each is used.
- **Listing source**: the one file of shared listing text that channel scripts read.
- **Channel**: a place putio-sync is published or listed, with its own files, metadata needs and status (active, on hold).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Every topic in FR-002 has an owning page after the rewrite, and no topic is explained in full in more than one place.
- **SC-002**: Two back-to-back screenshot runs with no UI change produce zero changed files.
- **SC-003**: The full screenshot set is made by one command in under 5 minutes on the maintainer's Mac, after the first build.
- **SC-004**: Changing the short description in one place updates every channel's files after running the scripts, with no hand edits.
- **SC-005**: The "check all channels" command reports drift for 100% of channels whose files differ from the source, and none for channels that match.
- **SC-006**: Zero network writes by any channel script (no pushes, uploads, submissions, PRs).

## Assumptions

- The existing screenshot tool (feature 054) and its fake-data server are the base; this feature extends them instead of starting over.
- The setup wizard and Doctor page can be shown with fake data; if the Doctor needs fake check results, those are added to the fake-data server.
- Committed images come from the maintainer's Mac; byte-identical images across different machines are not a goal.
- The channel list is the one checked in the repo on 2026-12-15: Docker (ghcr and the DHI variant), GitHub Releases, Debian, Snap, Homebrew, winget, Flatpak, the project site, and the Unraid, Umbrel, CasaOS and TrueNAS listings. The macOS and Windows installers take their text from the release build and get no script. Debian's description has drifted (an old CLI feature list), so it gets one.
- Store submissions for Unraid, Umbrel, CasaOS, TrueNAS, winget and Flathub stay on hold; this feature only prepares files.
- Flathub does not accept AI-assisted manifests, and the repo has no metainfo file. The Flathub script only reports which source fields a metainfo file would use, and the maintainer writes it by hand.
- CI for screenshots is documented, not built.
