"""packaging/truenas/putio-sync/: app.yaml, item.yaml, ix_values.yaml.
The chart `version` and `screenshots` belong to the TrueNAS apps repo."""
import re

import edit
import listing

MODE = "write"
APP = "packaging/truenas/putio-sync/app.yaml"
ITEM = "packaging/truenas/putio-sync/item.yaml"
VALUES = "packaging/truenas/putio-sync/ix_values.yaml"
PLACEHOLDER = "sha256:REPLACE_WITH_RELEASE_DIGEST"


def build(ctx):
    lst = ctx.listing
    links = lst["links"]
    app = ctx.read(APP)
    app = edit.yaml_scalar(app, "app_version", ctx.version)
    app = edit.yaml_scalar(app, "description", " ".join(listing.store_paragraphs(lst, "truenas")))
    app = edit.yaml_list(app, "keywords", lst["keywords"])
    app = edit.yaml_scalar(app, "home", links["homepage"])
    app = edit.yaml_scalar(app, "changelog_url", links["changelog"])
    item = edit.yaml_list(ctx.read(ITEM), "tags", lst["keywords"])

    values = ctx.read(VALUES)
    lines = values.splitlines(keepends=True)
    old_tag = edit._value_part(lines[edit.find_key(lines, "images.image.tag")]).strip("\"'")
    m = re.fullmatch(r"([^@]+)(?:@(.+))?", old_tag)
    tag, digest = m.group(1), m.group(2)
    notes = []
    if tag != ctx.version:
        digest = PLACEHOLDER
    if digest == PLACEHOLDER:
        notes.append(f"{VALUES}: a new image digest is needed for {ctx.version} "
                     f"(docker buildx imagetools inspect ghcr.io/devclinton/putio-sync:{ctx.version})")
    new_tag = ctx.version + (f"@{digest}" if digest else "")
    values = edit.yaml_scalar(values, "images.image.tag", new_tag)
    return {APP: app, ITEM: item, VALUES: values}, notes
