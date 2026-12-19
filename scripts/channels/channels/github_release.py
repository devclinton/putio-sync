"""GitHub Release notes: the CHANGELOG section for the version."""
MODE = "release-notes"


def build(ctx):
    return {f"target/channels/release-notes-{ctx.version}.md": ctx.changelog()}, []
