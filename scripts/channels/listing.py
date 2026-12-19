"""Loads packaging/listing.toml, the workspace version and CHANGELOG sections."""
import json
import os
import re
import textwrap
import tomllib

SUMMARY_MAX = 78
REQUIRED = ["name", "title", "summary", "description", "unofficial_note", "keywords", "icon"]
REQUIRED_LINKS = ["homepage", "source", "issues", "docs", "changelog"]
VERSION_RE = re.compile(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?")


class ListingError(Exception):
    """A problem with the inputs; run.py exits 2 with this message."""


def load(root):
    path = os.path.join(root, "packaging", "listing.toml")
    try:
        with open(path, "rb") as f:
            data = tomllib.load(f)
    except FileNotFoundError:
        raise ListingError("packaging/listing.toml not found") from None
    except tomllib.TOMLDecodeError as e:
        raise ListingError(f"packaging/listing.toml: {e}") from None
    for key in REQUIRED:
        if not data.get(key):
            raise ListingError(f"packaging/listing.toml: missing `{key}`")
    for key in REQUIRED_LINKS:
        if not data.get("links", {}).get(key):
            raise ListingError(f"packaging/listing.toml: missing `links.{key}`")
    summary = data["summary"]
    if len(summary) > SUMMARY_MAX:
        raise ListingError(f"packaging/listing.toml: `summary` is {len(summary)} characters, the limit is {SUMMARY_MAX}")
    if "\n" in summary or summary.endswith("."):
        raise ListingError("packaging/listing.toml: `summary` must be one line with no trailing period")
    return data


def workspace_version(root):
    with open(os.path.join(root, "Cargo.toml"), "rb") as f:
        cargo = tomllib.load(f)
    try:
        return cargo["workspace"]["package"]["version"]
    except KeyError:
        raise ListingError("Cargo.toml has no [workspace.package] version") from None


def norm_version(version):
    v = version[1:] if version.startswith("v") else version
    if not VERSION_RE.fullmatch(v):
        raise ListingError(f"not a version like 1.2.3: {version}")
    return v


def changelog_section(root, version):
    """The CHANGELOG.md section for `version`, without its heading, as
    scripts/changelog-section.sh prints it. None when it is missing."""
    want = "## [" + norm_version(version) + "]"
    with open(os.path.join(root, "CHANGELOG.md"), encoding="utf-8") as f:
        lines = f.read().split("\n")
    out, found = [], False
    for line in lines:
        if line.startswith("## ["):
            if found:
                break
            found = line.startswith(want)
            continue
        if found:
            out.append(line)
    if not found:
        return None
    text = "\n".join(out).strip("\n")
    return text + "\n" if text else None


def paragraphs(text):
    """Split on blank lines. A paragraph whose lines start with spaces is
    preformatted and kept as is; others become one line."""
    out = []
    for block in re.split(r"\n\s*\n", text.strip("\n")):
        lines = block.split("\n")
        if any(line.startswith(" ") for line in lines):
            out.append(block)
        else:
            out.append(" ".join(line.strip() for line in lines))
    return out


def is_pre(paragraph):
    return paragraph.startswith(" ")


def wrap(paras, width=None, indent=""):
    """Paragraphs to text, each wrapped at `width` (None: one line each),
    separated by a blank line."""
    out = []
    for p in paras:
        if is_pre(p) or width is None:
            out.append(p)
        else:
            out.append(fill(p, width, indent))
    return "\n\n".join(out)


def fill(text, width, indent="", subsequent=None):
    return textwrap.fill(text, width, initial_indent=indent,
                         subsequent_indent=indent if subsequent is None else subsequent,
                         break_long_words=False, break_on_hyphens=False)


def store_paragraphs(listing, channel, note=True):
    """Description paragraphs for a store: the description, with the
    channel's download-path sentence on the first paragraph, then its extra
    paragraphs, then the unofficial note."""
    paras = paragraphs(listing["description"])
    path = listing.get("container", {}).get("home_server_paths", {}).get(channel)
    if path:
        paras[0] = paras[0] + " " + path
    extra = listing.get("extra", {}).get(channel)
    if extra:
        paras += paragraphs(extra)
    if note:
        paras.append(listing["unofficial_note"])
    return paras


def raw_url(listing, repo_path):
    source = listing["links"]["source"]
    m = re.fullmatch(r"https://github\.com/([^/]+/[^/]+?)/?", source)
    if not m:
        raise ListingError(f"links.source is not a GitHub repo URL: {source}")
    return f"https://raw.githubusercontent.com/{m.group(1)}/main/{repo_path}"


def known_screenshots(root):
    """File names listed in site/screenshots/manifest.json, or the files in
    site/screenshots/ when there is no manifest yet."""
    folder = os.path.join(root, "site", "screenshots")
    manifest = os.path.join(folder, "manifest.json")
    if os.path.exists(manifest):
        with open(manifest, encoding="utf-8") as f:
            data = json.load(f)
        names = set()
        for shot in data.get("shots", []):
            for key in ("file", "webp"):
                if isinstance(shot.get(key), str):
                    names.add(shot[key])
        return names
    return set(os.listdir(folder)) if os.path.isdir(folder) else set()
