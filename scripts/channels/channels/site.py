"""site/index.html <title> and meta description."""
import edit
import listing

MODE = "write"
FILE = "site/index.html"


def build(ctx):
    lst = ctx.listing
    old = ctx.read(FILE)
    summary = lst["summary"]
    title = f"{lst['name']}: {summary[0].lower()}{summary[1:]}"
    meta = listing.paragraphs(lst["description"])[0]
    text = edit.html_title(old, title)
    text = edit.html_meta(text, "description", meta)
    notes = []
    if text != old and edit.html_title(old, title) != old:
        notes.append("the page title changed; refresh the landing translations with "
                     "site/tools/landing_i18n.py translate (needs atranslate-cli)")
    return {FILE: text}, notes
