import ast
import os
import unittest

from helpers import CHANNELS, make_root, run_cli, snapshot
import run

# The files each channel may change, relative to the repo root
OWNED = {
    "github_release": {"target/channels/release-notes-0.6.1.md"},
    "snap": {"snap/snapcraft.yaml"},
    "homebrew": {"packaging/homebrew/putio-sync.rb", "packaging/homebrew/tap-repository/Formula/putio-sync.rb"},
    "site": {"site/index.html"},
    "docker": {".github/workflows/docker.yml", ".github/workflows/docker-dhi.yml", "packaging/docker/README.md"},
    "debian": {"packaging/debian/DEBIAN/control"},
    "unraid": {"packaging/unraid/putio-sync.xml"},
    "umbrel": {"packaging/umbrel/putio-sync/umbrel-app.yml", "packaging/umbrel/putio-sync/docker-compose.yml"},
    "casaos": {"packaging/casaos/putio-sync/docker-compose.yml"},
    "truenas": {"packaging/truenas/putio-sync/app.yaml", "packaging/truenas/putio-sync/item.yaml",
                "packaging/truenas/putio-sync/ix_values.yaml"},
    "winget": {f"target/channels/winget/devclinton.putio-sync{s}.yaml" for s in ("", ".locale.en-US", ".installer")},
    "flathub": set(),
}


def read(root, rel):
    with open(os.path.join(root, rel), encoding="utf-8") as f:
        return f.read()


class Channels(unittest.TestCase):
    def test_every_channel_is_covered(self):
        self.assertEqual(set(OWNED), set(run.CHANNELS))

    def test_each_channel_changes_only_its_files(self):
        for name, owned in OWNED.items():
            with self.subTest(name):
                root = make_root()
                before = snapshot(root)
                code, out, err = run_cli(root, name)
                self.assertEqual(code, 0, err)
                after = snapshot(root)
                changed = {k for k in set(before) | set(after) if before.get(k) != after.get(k)}
                self.assertTrue(changed <= owned, changed - owned)

    def test_check_exits_1_when_stale_then_0(self):
        root = make_root()
        for name in ["snap", "homebrew", "site", "docker", "debian", "unraid", "umbrel", "casaos", "truenas"]:
            with self.subTest(name):
                code, out, _ = run_cli(root, name, "--check")
                self.assertEqual(code, 1)
                self.assertIn("+++ b/", out)
                before = snapshot(root)
                self.assertEqual(run_cli(root, name)[0], 0)
                self.assertNotEqual(before, snapshot(root))
                self.assertEqual(run_cli(root, name, "--check")[0], 0)
                # a second write changes nothing
                before = snapshot(root)
                run_cli(root, name)
                self.assertEqual(before, snapshot(root))
        self.assertEqual(run_cli(root, "all", "--check")[0], 0)

    def test_release_values_are_kept(self):
        root = make_root()
        run_cli(root, "all")
        self.assertIn('sha256 "CHECKSUM_HERE"', read(root, "packaging/homebrew/putio-sync.rb"))
        self.assertIn("putio-sync:0.6.1@sha256:REPLACE_WITH_RELEASE_DIGEST",
                      read(root, "packaging/umbrel/putio-sync/docker-compose.yml"))
        winget = read(root, "target/channels/winget/devclinton.putio-sync.installer.yaml")
        self.assertIn("InstallerSha256: 7E2CAF3EF2FAE577932EDC16E04ABCCBFA58BF32D35A0422EA5605475B42237D", winget)
        # TrueNAS: a digest for another tag is replaced, never carried to the new tag
        self.assertIn('tag: "0.6.1@sha256:REPLACE_WITH_RELEASE_DIGEST"',
                      read(root, "packaging/truenas/putio-sync/ix_values.yaml"))
        app = read(root, "packaging/truenas/putio-sync/app.yaml")
        self.assertIn("version: 1.0.2\n", app)
        self.assertIn("screenshots: []\n", app)

    def test_digest_kept_when_the_tag_matches(self):
        root = make_root()
        p = os.path.join(root, "packaging/truenas/putio-sync/ix_values.yaml")
        text = read(root, "packaging/truenas/putio-sync/ix_values.yaml").replace('"0.4.0@', '"0.6.1@')
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        run_cli(root, "truenas")
        self.assertIn('tag: "0.6.1@sha256:c78c8c315cd5213304d94fb41a678173ea925fcb48a25c1a39ffddca4084b85c"',
                      read(root, "packaging/truenas/putio-sync/ix_values.yaml"))

    def test_version_flag(self):
        root = make_root()
        code, _, err = run_cli(root, "homebrew", "--version", "v0.6.0")
        self.assertEqual(code, 0, err)
        self.assertIn('version "0.6.0"', read(root, "packaging/homebrew/putio-sync.rb"))

    def test_on_hold_channels(self):
        root = make_root()
        before = snapshot(root)
        code, out, _ = run_cli(root, "flathub")
        self.assertEqual(code, 0)
        self.assertTrue(out.startswith("on hold: "))
        self.assertEqual(before, snapshot(root))
        code, out, _ = run_cli(root, "winget")
        self.assertTrue(out.startswith("on hold: "))
        self.assertIn("PackageVersion: 0.6.1", read(root, "target/channels/winget/devclinton.putio-sync.yaml"))
        self.assertIn("PackageVersion: 0.2.1", read(root, "packaging/winget/manifests/devclinton.putio-sync.yaml"))

    def test_bad_input_exits_2(self):
        root = make_root()
        self.assertEqual(run_cli(root, "nope")[0], 2)
        code, _, err = run_cli(root, "github_release", "--version", "9.9.9")
        self.assertEqual(code, 2)
        self.assertIn("no section for 9.9.9", err)
        os.remove(os.path.join(root, "site/screenshots/manifest.json"))
        code, _, err = run_cli(root, "casaos")
        self.assertEqual(code, 2)
        self.assertIn("status-desktop-light.png", err)

    def test_release_notes(self):
        root = make_root()
        code, out, _ = run_cli(root, "github_release")
        self.assertEqual(code, 0)
        self.assertEqual(read(root, "target/channels/release-notes-0.6.1.md"), "### Fixed\n\n- A fixed thing.\n")

    def test_no_network_or_process_calls(self):
        banned = {"urllib", "http", "socket", "subprocess", "requests"}
        folder = os.path.join(CHANNELS, "channels")
        files = [os.path.join(folder, f) for f in os.listdir(folder) if f.endswith(".py")]
        files += [os.path.join(CHANNELS, f) for f in ("run.py", "edit.py", "listing.py")]
        for path in files:
            with open(path, encoding="utf-8") as f:
                tree = ast.parse(f.read())
            for node in ast.walk(tree):
                names = []
                if isinstance(node, ast.Import):
                    names = [a.name for a in node.names]
                elif isinstance(node, ast.ImportFrom):
                    names = [node.module or ""]
                for n in names:
                    self.assertNotIn(n.split(".")[0], banned, f"{path} imports {n}")


if __name__ == "__main__":
    unittest.main()
