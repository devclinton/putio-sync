"""Both Homebrew formula copies. sha256 is a release value and stays."""
import edit

MODE = "write"
FILES = ["packaging/homebrew/putio-sync.rb", "packaging/homebrew/tap-repository/Formula/putio-sync.rb"]


def build(ctx):
    lst = ctx.listing
    url = f"{lst['links']['source']}/archive/refs/tags/v{ctx.version}.tar.gz"
    out, notes = {}, []
    for rel in FILES:
        old = ctx.read(rel)
        text = edit.ruby_string(old, "desc", lst["summary"])
        text = edit.ruby_string(text, "homepage", lst["links"]["homepage"])
        text = edit.ruby_string(text, "url", url)
        text = edit.ruby_string(text, "version", ctx.version)
        out[rel] = text
        if url not in old:
            notes.append(f"{rel}: sha256 is for the old tarball; the release workflow sets it")
    return out, notes
