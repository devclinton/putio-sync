"""packaging/debian/DEBIAN/control"""
import re

import edit
import listing

MODE = "write"
FILE = "packaging/debian/DEBIAN/control"
WIDTH = 78


def long_description(lst):
    lines = []
    for p in listing.store_paragraphs(lst, "debian", note=False):
        if lines:
            lines.append(" .")
        lines += listing.fill(p, WIDTH, " ").split("\n")
    lines.append(" .")
    lines.append(" Features:")
    for f in lst.get("features", []):
        lines += listing.fill(f, WIDTH, "  * ", "    ").split("\n")
    lines.append(" .")
    lines.append(" " + lst["unofficial_note"])
    return "\n".join(lines)


def field(text, name, value):
    """Replace a control field and its continuation lines."""
    rx = re.compile(r"^" + name + r":.*\n(?:[ \t].*\n?)*", re.M)
    if len(rx.findall(text)) != 1:
        raise edit.EditError(f"{FILE}: field {name} not found exactly once")
    return rx.sub(lambda m: f"{name}: {value}\n", text, count=1)


def build(ctx):
    lst = ctx.listing
    text = ctx.read(FILE)
    text = field(text, "Version", ctx.version)
    text = field(text, "Homepage", lst["links"]["homepage"])
    text = field(text, "Description", lst["summary"] + "\n" + long_description(lst))
    return {FILE: text}, []
