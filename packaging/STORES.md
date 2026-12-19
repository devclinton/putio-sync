# Home-server app stores

None of these is submitted: all submissions are on hold. Until a store lists putio-sync, users install it as a custom app or template URL.

Listings for the app stores that home-server owners browse. Each one installs the
release image `ghcr.io/devclinton/putio-sync`, so nothing here builds anything.

| Store | Files | Status |
|-------|-------|--------|
| Unraid Community Applications | [`unraid/putio-sync.xml`](unraid/putio-sync.xml) | On hold, not submitted |
| Umbrel App Store | [`umbrel/putio-sync/`](umbrel/putio-sync/) | On hold, not submitted |
| CasaOS / ZimaOS App Store | [`casaos/putio-sync/`](casaos/putio-sync/) | On hold, not submitted |
| TrueNAS SCALE Apps (community train) | [`truenas/putio-sync/`](truenas/putio-sync/) | On hold, not submitted |
| Runtipi, Portainer, Dockge (and TrueNAS until it's listed) | [`docker-compose/compose.yaml`](docker-compose/compose.yaml) | Custom app; Runtipi's official store takes no new apps |

## Before any submission

1. The repository and the ghcr package are public, and the repository has a `LICENSE`.
2. A tagged release exists (`v<version>`), so the image has a version tag and an
   arm64 build. Pushes to main build amd64 only.
3. Two-factor authentication is on for the GitHub account (Unraid requires it).
4. Every listing says putio-sync is unofficial and not affiliated with Put.io, and the
   icon has no Put.io branding. Keep it that way.

On each release, bump the version in the Umbrel and CasaOS files (and the Umbrel digest)
and open an update PR in their store repositories. Until the TrueNAS app is listed, also
bump `app_version`, `version` and the image tag and digest in `truenas/putio-sync/`; once
it is listed, their Renovate bot does that.

## Unraid Community Applications

The published template lives in its own repository,
[devclinton/unraid-templates](https://github.com/devclinton/unraid-templates), with a
`ca_profile.xml`. CA scans whole repositories for XML, and this one also holds
`packaging/macos/distribution.xml`. [`unraid/putio-sync.xml`](unraid/putio-sync.xml) is
the source copy. Change it here, then copy it over `putio-sync.xml` in unraid-templates.
Both copies set `TemplateURL` to the unraid-templates raw URL.

1. Load the template once on an Unraid server: Docker › Add Container › Template, paste
   the raw URL, check the fields, and **Apply**. CA only supports XML as the Docker tab
   saves it. If the saved file differs, carry the changes into the template by hand.
   Don't copy `/boot/config/plugins/dockerMan/templates-user/my-putio-sync.xml` itself:
   it holds your API token, your paths and `my-` fields such as `DateInstalled`.
2. Open a support thread in the forum's Docker Containers board, and set `<Support>` in
   both copies to it.
3. Submit unraid-templates through the form linked from the "CA Application Policies"
   thread on the Unraid forum, and confirm that two-factor authentication is on for the
   GitHub account. Approval takes up to 48 hours. Check Apps › Statistics ›
   Repositories, and Template Errors if the app doesn't show.

## Umbrel

1. After the release, get the multi-arch digest and replace
   `REPLACE_WITH_RELEASE_DIGEST`:
   `docker buildx imagetools inspect ghcr.io/devclinton/putio-sync:<version>`
2. Fork `getumbrel/umbrel-apps`, copy `umbrel/putio-sync/` to the repository root, run
   `npm run lint:apps -- putio-sync --check-images`, and test on umbrelOS (amd64 and
   arm64 if you can).
3. Open a PR titled "Add putio-sync" using their template, with screenshots (from
   `site/screenshots/`, made by `site/tools/screenshots.mjs`) and the
   icon URL; Umbrel makes the gallery images. Set `submission` to the PR URL.
   `port: 15432` must not clash with another app; the linter checks it.

Umbrel's data folders belong to 1000:1000, so the container runs as that user. The
app password (`APP_PASSWORD`) is the web UI token, and the setup wizard accepts it.

## CasaOS / ZimaOS

1. Fork `IceWhaleTech/CasaOS-AppStore`, copy `casaos/putio-sync/` to
   `Apps/putio-sync/`, and add `icon.png` (from `snap/gui/putio-sync.png`) and one or
   two screenshots from `site/screenshots/`.
2. Run `docker compose config -q` and `./scripts/build_dist.sh`, then open a PR saying
   it is a new app, what it does, and how you tested it.

## TrueNAS SCALE

The catalog is [`truenas/apps`](https://github.com/truenas/apps) (Docker Compose based
since 24.10). New apps go in the **community** train only; `stable` and `enterprise`
belong to iXsystems. `truenas/putio-sync/` mirrors `ix-dev/community/putio-sync/`:
`app.yaml`, `item.yaml`, `ix_values.yaml`, `questions.yaml`, `README.md` and
`templates/` (the Jinja2 `docker-compose.yaml` plus two test value files). It was copied
from their `qbittorrent` app and runs as 568:568 (the `apps` user), with a permissions
container that checks the folders' owner first. `HOME` is set to `/config`, since any
uid other than the image's own falls back to `/` and can't write its logs.

AI-assisted PRs are allowed, but the PR template has a "Part or All of this PR was
generated by an LLM" box to tick, and maintainers close PRs that don't follow the
repository's patterns. Their `CONTRIBUTIONS.md` has an inclusion policy that lets them
reject any app; putio-sync is not in a rejected category.

1. Open an issue in `truenas/apps` titled "New app: putio-sync (community train)":
   what it does, that you maintain it, the image (`ghcr.io/devclinton/putio-sync`,
   multi-arch, runs as any uid, `/health` healthcheck, MIT), and that it is unofficial
   and not affiliated with Put.io. Wait for a reply before the PR.
2. Fork `truenas/apps`, copy `truenas/putio-sync/` to `ix-dev/community/putio-sync/`, and
   bump `date_added` and the image tag and digest in `ix_values.yaml` and `app_version` if
   a newer release is out
   (`docker buildx imagetools inspect ghcr.io/devclinton/putio-sync:<version>`).
3. In the fork, run `./.github/scripts/port_validation.py`. The web port (30569) and
   metrics port (30570) were free on 2026-11-10; if another app took them since, use the
   ports it prints in `questions.yaml`.
4. Run `./.github/scripts/generate_metadata.py --app putio-sync --train community`
   (it fills `capabilities`, regenerates `item.yaml` and may add a warnings block to the
   README), then `./.github/scripts/ci.py --app putio-sync --train community
   --test-file basic-values.yaml` and the same with `metrics-token-values.yaml`.
   Commit nothing under `templates/library/` or `templates/rendered/`.
5. Open the PR with the "App Addition" template: link the issue, tick the LLM box, attach
   `snap/gui/putio-sync.png` (512×512) and one or two screenshots from
   `site/screenshots/`. The reviewer uploads them to their CDN; then put the URLs they
   give in `icon` and `screenshots` in `app.yaml`.

Already checked here: their validator (`apps_dev_charts_validate` in
`ghcr.io/truenas/apps_validation:slim`) passes, both test files render, and the rendered
compose comes up healthy on the amd64 image as 568:568 with the token and metrics.
Releases after the listing are picked up by their Renovate bot, since the tag is plain
semver.

## Custom apps (Runtipi, TrueNAS SCALE, Portainer, Dockge)

Point users at `docker-compose/compose.yaml`; the guides under `site/book/src/guides/` have the steps.
