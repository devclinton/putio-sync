"""winget: dry-run copies in target/channels/winget/. On hold."""
import edit
import listing

MODE = "dry-run"
HOLD = "winget submission waits for a PAT and the package ID rename (packaging/STORES.md)"
SRC = "packaging/winget/manifests"
OUT = "target/channels/winget"
NAMES = ["devclinton.putio-sync.yaml", "devclinton.putio-sync.locale.en-US.yaml",
         "devclinton.putio-sync.installer.yaml"]
SOURCES = {f"{OUT}/{n}": f"{SRC}/{n}" for n in NAMES}


def build(ctx):
    lst = ctx.listing
    links = lst["links"]
    out = {}
    for dest, src in SOURCES.items():
        text = edit.yaml_scalar(ctx.read(src), "PackageVersion", ctx.version)
        if src.endswith(".locale.en-US.yaml"):
            text = edit.yaml_scalar(text, "ShortDescription", lst["summary"])
            text = edit.yaml_block(text, "Description", listing.wrap(listing.store_paragraphs(lst, "winget"), 90))
            text = edit.yaml_list(text, "Tags", sorted(lst["keywords"]))
            text = edit.yaml_scalar(text, "PackageUrl", links["source"])
            text = edit.yaml_scalar(text, "PublisherSupportUrl", links["issues"])
            text = edit.yaml_scalar(text, "ReleaseNotesUrl", f"{links['releases']}/tag/v{ctx.version}")
        out[dest] = text
    notes = ["installer URLs and InstallerSha256 are kept; set them from the release assets before submitting"]
    return out, notes
