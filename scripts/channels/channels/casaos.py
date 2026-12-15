"""packaging/casaos/putio-sync/docker-compose.yml"""
import edit
import listing

MODE = "write"
FILE = "packaging/casaos/putio-sync/docker-compose.yml"
IMAGE = "ghcr.io/devclinton/putio-sync"


def build(ctx):
    lst = ctx.listing
    links = lst["links"]
    text = ctx.read(FILE)
    text, _ = edit.image_ref(text, IMAGE, ctx.version)
    text = edit.yaml_scalar(text, "x-casaos.version", ctx.version)
    text = edit.yaml_scalar(text, "x-casaos.icon", listing.raw_url(lst, lst["icon"]))
    shots = [listing.raw_url(lst, "site/screenshots/" + n) for n in ctx.screenshots("casaos")]
    text = edit.yaml_list(text, "x-casaos.screenshot_link", shots)
    text = edit.yaml_scalar(text, "x-casaos.title.en_US", lst["name"])
    text = edit.yaml_scalar(text, "x-casaos.tagline.en_US", lst["summary"])
    text = edit.yaml_block(text, "x-casaos.description.en_US",
                           "\n\n".join(listing.store_paragraphs(lst, "casaos")))
    text = edit.yaml_scalar(text, "x-casaos.website", links["homepage"])
    text = edit.yaml_scalar(text, "x-casaos.repo", links["source"])
    text = edit.yaml_scalar(text, "x-casaos.support", links["issues"])
    return {FILE: text}, []
