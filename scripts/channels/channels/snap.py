"""snap/snapcraft.yaml"""
import edit
import listing

MODE = "write"
FILE = "snap/snapcraft.yaml"
WIDTH = 78


def description(lst):
    paras = listing.paragraphs(lst["description"])
    out = [listing.wrap(paras, WIDTH)]
    feats = ["Features:", ""]
    for f in lst.get("features", []):
        feats.append(listing.fill(f, WIDTH, "* ", "  "))
    out.append("\n".join(feats))
    extra = lst.get("extra", {}).get("snap")
    if extra:
        out.append(listing.wrap(listing.paragraphs(extra), WIDTH))
    out.append(listing.fill(lst["unofficial_note"], WIDTH))
    tr = lst.get("translations", {})
    if tr:
        out.append("In other languages")
        out += [f"{t['heading']} {t['description']}" for t in tr.values()]
    return "\n\n".join(out) + "\n"


def build(ctx):
    lst = ctx.listing
    text = ctx.read(FILE)
    text = edit.yaml_scalar(text, "version", ctx.version)
    text = edit.yaml_scalar(text, "title", lst["title"])
    text = edit.yaml_scalar(text, "summary", lst["summary"])
    text = edit.yaml_block(text, "description", description(lst))
    text = edit.yaml_scalar(text, "website", lst["links"]["homepage"])
    return {FILE: text}, []
