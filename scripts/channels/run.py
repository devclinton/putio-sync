#!/usr/bin/env python3
"""Regenerate one channel's listing files from packaging/listing.toml.

  python3 scripts/channels/run.py <channel>|all [--version X.Y.Z] [--check]

Writes only the keys each channel owns, then prints a diff. --check writes
nothing and exits 1 when a file is out of date. No network calls, and
nothing is committed, pushed or submitted anywhere: copying a listing to a
store repo stays a manual step (packaging/STORES.md).

Exit codes: 0 done or no change, 1 out of date (--check), 2 bad input.
"""
import argparse
import difflib
import importlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import edit  # noqa: E402
import listing as listing_mod  # noqa: E402

# The order `all` runs them in (contracts/channels-cli.md)
CHANNELS = ["github_release", "snap", "homebrew", "site", "docker", "debian",
            "unraid", "umbrel", "casaos", "truenas", "winget", "flathub"]


class Context:
    def __init__(self, root, version=None):
        self.root = root
        self.listing = listing_mod.load(root)
        self.version = listing_mod.norm_version(version or listing_mod.workspace_version(root))

    def path(self, rel):
        return os.path.join(self.root, rel)

    def read(self, rel):
        try:
            with open(self.path(rel), encoding="utf-8", newline="") as f:
                return f.read()
        except FileNotFoundError:
            raise listing_mod.ListingError(f"{rel} not found") from None

    def changelog(self):
        text = listing_mod.changelog_section(self.root, self.version)
        if text is None:
            raise listing_mod.ListingError(f"CHANGELOG.md has no section for {self.version}")
        return text

    def screenshots(self, channel):
        names = self.listing.get("screenshots", {}).get(channel, [])
        known = listing_mod.known_screenshots(self.root)
        for n in names:
            if n not in known:
                raise listing_mod.ListingError(f"screenshots.{channel}: {n} is not in site/screenshots/manifest.json")
        return names


def diff(rel, old, new):
    return "".join(difflib.unified_diff(
        old.splitlines(keepends=True), new.splitlines(keepends=True),
        fromfile=f"a/{rel}", tofile=f"b/{rel}"))


def read_file(path):
    with open(path, encoding="utf-8", newline="") as f:
        return f.read()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text)


def run_channel(ctx, name, check, out):
    mod = importlib.import_module(f"channels.{name}")
    if getattr(mod, "HOLD", None):
        print(f"on hold: {mod.HOLD}", file=out)
    mode = mod.MODE
    if mode == "report":
        for line in mod.report(ctx):
            print(line, file=out)
        return 0
    files, notes = mod.build(ctx)
    stale = 0
    for rel, new in files.items():
        if mode == "dry-run":
            src = mod.SOURCES[rel]
            old_src = ctx.read(src)
            dest = ctx.path(rel)
            if check:
                continue
            if not os.path.exists(dest) or read_file(dest) != new:
                write(dest, new)
            d = diff(src, old_src, new)
            print(f"dry run: wrote {rel}" + ("" if d else " (same as the source)"), file=out)
            if d:
                print(d, end="", file=out)
            continue
        dest = ctx.path(rel)
        old = read_file(dest) if os.path.exists(dest) else ""
        if mode == "release-notes":
            if not check and old != new:
                write(dest, new)
            if not check:
                print(f"wrote {rel}:\n", file=out)
                print(new, end="", file=out)
            continue
        if old == new:
            continue
        print(diff(rel, old, new), end="", file=out)
        if check:
            stale = 1
        else:
            write(dest, new)
    if not check:
        for n in notes:
            print(f"note: {n}", file=out)
    return stale


def main(argv=None, out=sys.stdout, err=sys.stderr):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("channel", help="one of: all, " + ", ".join(CHANNELS))
    p.add_argument("--version", help="defaults to Cargo.toml's workspace version; a leading v is fine")
    p.add_argument("--check", action="store_true", help="write nothing; exit 1 if out of date")
    p.add_argument("--root", default=os.path.normpath(os.path.join(HERE, "..", "..")), help=argparse.SUPPRESS)
    args = p.parse_args(argv)
    if args.channel != "all" and args.channel not in CHANNELS:
        print(f"error: unknown channel {args.channel}; use one of: all, {', '.join(CHANNELS)}", file=err)
        return 2
    names = CHANNELS if args.channel == "all" else [args.channel]
    status = 0
    try:
        ctx = Context(args.root, args.version)
        for name in names:
            if len(names) > 1:
                print(f"== {name}", file=out)
            status |= run_channel(ctx, name, args.check, out)
    except (listing_mod.ListingError, edit.EditError) as e:
        print(f"error: {e}", file=err)
        return 2
    return status


if __name__ == "__main__":
    sys.exit(main())
