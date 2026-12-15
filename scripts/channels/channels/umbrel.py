"""packaging/umbrel/putio-sync/: umbrel-app.yml and docker-compose.yml"""
import re

import edit
import listing

MODE = "write"
APP = "packaging/umbrel/putio-sync/umbrel-app.yml"
COMPOSE = "packaging/umbrel/putio-sync/docker-compose.yml"
IMAGE = "ghcr.io/devclinton/putio-sync"


def release_notes(section):
    """The CHANGELOG section as plain text: `### Fixed` becomes `Fixed:`."""
    return re.sub(r"^#+ (.+)$", r"\1:", section, flags=re.M)


def build(ctx):
    lst = ctx.listing
    links = lst["links"]
    app = ctx.read(APP)
    app = edit.yaml_scalar(app, "version", ctx.version)
    app = edit.yaml_scalar(app, "tagline", lst["summary"])
    app = edit.yaml_block(app, "description", "\n\n".join(listing.store_paragraphs(lst, "umbrel")))
    app = edit.yaml_block(app, "releaseNotes", release_notes(ctx.changelog()))
    app = edit.yaml_scalar(app, "website", links["homepage"])
    app = edit.yaml_scalar(app, "repo", links["source"])
    app = edit.yaml_scalar(app, "support", links["issues"])
    compose, reset = edit.image_ref(ctx.read(COMPOSE), IMAGE, ctx.version)
    notes = []
    if "REPLACE_WITH_RELEASE_DIGEST" in compose:
        notes.append(f"{COMPOSE}: pin the release digest (docker buildx imagetools inspect {IMAGE}:{ctx.version})")
    return {APP: app, COMPOSE: compose}, notes
