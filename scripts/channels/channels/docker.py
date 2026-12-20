"""OCI labels in the image workflows, and packaging/docker/README.md."""
import json

import edit
import listing

MODE = "write"
WORKFLOW = ".github/workflows/docker.yml"
DHI = ".github/workflows/docker-dhi.yml"
README = "packaging/docker/README.md"
IMAGE = "ghcr.io/devclinton/putio-sync"
DESCRIPTION_MAX = 512  # ghcr shows at most this much of the label


def labels(lst):
    links = lst["links"]
    desc = " ".join(listing.store_paragraphs(lst, "docker"))
    if len(desc) > DESCRIPTION_MAX:
        desc = desc[:DESCRIPTION_MAX - 1].rsplit(" ", 1)[0] + "…"
    return [
        ("title", lst["name"]),
        ("description", desc),
        ("url", links["homepage"]),
        ("source", links["source"]),
        ("documentation", links.get("docker_docs", links["docs"])),
        ("licenses", "MIT"),
        ("vendor", lst["name"]),
    ]


def readme(lst):
    links = lst["links"]
    out = [f"# {lst['name']}", "",
           "<!-- Written by `make channels` from packaging/listing.toml; edit that file instead. -->", "",
           lst["summary"] + ".", ""]
    out += [listing.wrap(listing.paragraphs(lst["description"])), ""]
    out += ["## Run it", "", "```sh",
            "docker run -d --name putio-sync -p 15432:15432 \\",
            "  -v ./config:/config -v ./downloads:/downloads \\",
            f"  {IMAGE}:latest",
            "docker logs putio-sync   # shows a one-time setup code",
            "```", "",
            "Open http://localhost:15432/, enter the code, and the setup wizard connects Put.io.", "",
            "## Features", ""]
    out += [f"- {f}" for f in lst.get("features", [])]
    out += ["", "## Links", "",
            f"- Docker guide: {links.get('docker_docs', links['docs'])}",
            f"- Docs: {links['docs']}",
            f"- Source: {links['source']}",
            f"- Issues: {links['issues']}",
            f"- Changelog: {links['changelog']}", "",
            lst["unofficial_note"], ""]
    return "\n".join(out)


def build(ctx):
    lst = ctx.listing
    pairs = labels(lst)
    wf = ctx.read(WORKFLOW)
    wf = edit.marker_block(wf, "docker-labels", ["labels: |"] + [
        f"  org.opencontainers.image.{k}={v}" for k, v in pairs])
    # docker-dhi.yml sets the source label from github.repository itself
    dhi = ctx.read(DHI)
    dhi = edit.marker_block(dhi, "docker-labels", [
        f"OCI_{k.upper()}: {json.dumps(v, ensure_ascii=False)}" for k, v in pairs if k != "source"])
    return {WORKFLOW: wf, DHI: dhi, README: readme(lst)}, []
