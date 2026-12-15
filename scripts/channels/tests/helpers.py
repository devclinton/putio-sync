"""Shared setup: a temp copy of the fixtures plus the real listing.toml."""
import atexit
import io
import os
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHANNELS = os.path.dirname(HERE)
REPO = os.path.normpath(os.path.join(CHANNELS, "..", ".."))
FIXTURES = os.path.join(HERE, "fixtures")
sys.path.insert(0, CHANNELS)

import run  # noqa: E402


def make_root():
    root = tempfile.mkdtemp(prefix="channels-test-")
    atexit.register(shutil.rmtree, root, ignore_errors=True)
    shutil.copytree(FIXTURES, root, dirs_exist_ok=True)
    os.makedirs(os.path.join(root, "packaging"), exist_ok=True)
    shutil.copy(os.path.join(REPO, "packaging", "listing.toml"), os.path.join(root, "packaging", "listing.toml"))
    return root


def snapshot(root):
    out = {}
    for d, _, files in os.walk(root):
        for f in files:
            p = os.path.join(d, f)
            with open(p, "rb") as fh:
                out[os.path.relpath(p, root)] = fh.read()
    return out


def run_cli(root, *args):
    out, err = io.StringIO(), io.StringIO()
    code = run.main(list(args) + ["--root", root], out=out, err=err)
    return code, out.getvalue(), err.getvalue()
