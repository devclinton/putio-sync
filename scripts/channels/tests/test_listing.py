import os
import re
import subprocess
import unittest

from helpers import REPO, make_root
import listing


def set_listing(root, old, new):
    p = os.path.join(root, "packaging", "listing.toml")
    with open(p, encoding="utf-8") as f:
        text = f.read()
    assert old in text, old
    with open(p, "w", encoding="utf-8") as f:
        f.write(text.replace(old, new, 1))


class Listing(unittest.TestCase):
    def setUp(self):
        self.root = make_root()

    def test_loads(self):
        data = listing.load(self.root)
        self.assertLessEqual(len(data["summary"]), listing.SUMMARY_MAX)
        self.assertIn("Put.io", data["unofficial_note"])

    def test_summary_over_78_is_rejected(self):
        data = listing.load(self.root)
        set_listing(self.root, f'summary = "{data["summary"]}"', 'summary = "' + "x" * 79 + '"')
        with self.assertRaisesRegex(listing.ListingError, "79 characters"):
            listing.load(self.root)

    def test_missing_unofficial_note_fails(self):
        set_listing(self.root, "unofficial_note =", "# unofficial_note =")
        with self.assertRaisesRegex(listing.ListingError, "unofficial_note"):
            listing.load(self.root)

    def test_workspace_version(self):
        self.assertEqual(listing.workspace_version(self.root), "0.6.1")
        self.assertEqual(listing.norm_version("v0.6.1"), "0.6.1")
        with self.assertRaises(listing.ListingError):
            listing.norm_version("latest")

    def test_changelog_section(self):
        self.assertEqual(listing.changelog_section(self.root, "0.6.1"), "### Fixed\n\n- A fixed thing.\n")
        self.assertEqual(listing.changelog_section(self.root, "v0.6.1"), "### Fixed\n\n- A fixed thing.\n")
        self.assertIsNone(listing.changelog_section(self.root, "9.9.9"))

    def test_changelog_matches_the_shell_script(self):
        script = os.path.join(REPO, "scripts", "changelog-section.sh")
        changelog = os.path.join(REPO, "CHANGELOG.md")
        with open(changelog, encoding="utf-8") as f:
            versions = re.findall(r"^## \[(\d+\.\d+\.\d+)\]", f.read(), re.M)[:5]
        for v in versions:
            want = subprocess.run(["bash", script, v], capture_output=True, text=True,
                                  env={**os.environ, "CHANGELOG": changelog}, check=True).stdout
            self.assertEqual(listing.changelog_section(REPO, v), want, v)

    def test_paragraphs_keep_preformatted_lines(self):
        paras = listing.paragraphs("one\ntwo\n\n  cmd a\n  cmd b\n\nthree")
        self.assertEqual(paras, ["one two", "  cmd a\n  cmd b", "three"])


if __name__ == "__main__":
    unittest.main()
