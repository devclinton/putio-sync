"""Flathub: report only. Flathub rejects AI-assisted submissions, so the
metainfo file is written by hand; this lists what it would take."""
import listing

MODE = "report"
HOLD = "Flathub submission is on hold, and the metainfo file is written by hand (packaging/STORES.md)"


def report(ctx):
    lst = ctx.listing
    links = lst["links"]
    return [
        "A metainfo file (io.github.devclinton.putio-sync.metainfo.xml) would use:",
        f"  <name>            {lst['name']}",
        f"  <summary>         {lst['summary']}",
        "  <description>     listing.toml description, features and unofficial_note",
        f"  <url homepage>    {links['homepage']}",
        f"  <url bugtracker>  {links['issues']}",
        f"  <url vcs-browser> {links['source']}",
        f"  <release>         {ctx.version}",
        "  <screenshots>     site/screenshots/manifest.json",
        "Nothing written.",
    ]
