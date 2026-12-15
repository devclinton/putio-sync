"""packaging/unraid/putio-sync.xml"""
import edit
import listing

MODE = "write"
FILE = "packaging/unraid/putio-sync.xml"


def build(ctx):
    lst = ctx.listing
    links = lst["links"]
    text = ctx.read(FILE)
    overview = " ".join(listing.store_paragraphs(lst, "unraid"))
    text = edit.xml_text(text, "Overview", overview)
    text = edit.xml_text(text, "Project", links["homepage"])
    text = edit.xml_text(text, "Support", links["docs"])
    text = edit.xml_text(text, "ReadMe", links.get("docker_docs", links["docs"]))
    text = edit.xml_text(text, "Icon", listing.raw_url(lst, lst["icon"]))
    return {FILE: text}, [
        "the store reads devclinton/unraid-templates; copy this file there by hand (packaging/STORES.md)"]
