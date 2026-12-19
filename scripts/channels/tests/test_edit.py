import textwrap
import unittest

from helpers import run  # noqa: F401  (puts scripts/channels on sys.path)
import edit

YAML = textwrap.dedent("""\
    # a comment that must survive
    name: app
    version: '0.1.0'
    summary: old summary   
    description: |
      old line one

      old line two
    folded: >-
      one
      two
    nested:
      inner:
        en_US: old
      other: keep
    list:
      - a
      - b
    flat:
    - x
    after: 1
    """)


class YamlEditors(unittest.TestCase):
    def test_scalar_keeps_quote_style_and_rest(self):
        out = edit.yaml_scalar(YAML, "version", "0.2.0")
        self.assertIn("version: '0.2.0'\n", out)
        self.assertEqual(out.replace("'0.2.0'", "'0.1.0'"), YAML)

    def test_plain_scalar_and_quoting(self):
        self.assertIn("summary: new\n", edit.yaml_scalar(YAML, "summary", "new"))
        self.assertIn('summary: "a: b"\n', edit.yaml_scalar(YAML, "summary", "a: b"))
        self.assertEqual(edit.yaml_quote("0.6.1"), "0.6.1")
        self.assertEqual(edit.yaml_quote("1.0"), '"1.0"')
        self.assertEqual(edit.yaml_quote("yes"), '"yes"')

    def test_block_literal(self):
        out = edit.yaml_block(YAML, "description", "new one\n\nnew two\n")
        self.assertIn("description: |\n  new one\n\n  new two\nfolded:", out)
        self.assertTrue(out.startswith("# a comment that must survive\n"))

    def test_block_folded(self):
        out = edit.yaml_block(YAML, "folded", "para one\n\npara two", width=88)
        self.assertIn("folded: >-\n  para one\n\n\n  para two\nnested:", out)

    def test_block_from_plain_scalar(self):
        out = edit.yaml_block("notes: \"\"\nnext: 1\n", "notes", "a\nb\n")
        self.assertEqual(out, "notes: |-\n  a\n  b\nnext: 1\n")

    def test_dotted_path(self):
        out = edit.yaml_scalar(YAML, "nested.inner.en_US", "new")
        self.assertIn("    en_US: new\n", out)
        self.assertIn("  other: keep\n", out)

    def test_lists_keep_item_indent(self):
        out = edit.yaml_list(YAML, "list", ["c"])
        self.assertIn("list:\n  - c\nflat:", out)
        out = edit.yaml_list(YAML, "flat", ["u", "z"])
        self.assertIn("flat:\n- u\n- z\nafter: 1\n", out)
        self.assertIn("flat: []\n", edit.yaml_list(YAML, "flat", []))

    def test_missing_or_duplicate_key(self):
        with self.assertRaises(edit.EditError):
            edit.yaml_scalar(YAML, "nope", "x")
        with self.assertRaises(edit.EditError):
            edit.yaml_scalar("a: 1\na: 2\n", "a", "x")

    def test_second_run_is_a_no_op(self):
        once = edit.yaml_block(YAML, "folded", "para one\n\npara two")
        self.assertEqual(edit.yaml_block(once, "folded", "para one\n\npara two"), once)
        once = edit.yaml_scalar(YAML, "summary", "new")
        self.assertEqual(edit.yaml_scalar(once, "summary", "new"), once)


class OtherEditors(unittest.TestCase):
    def test_xml_text(self):
        xml = "<C>\n  <Overview>old</Overview>\n  <Icon/>\n</C>\n"
        out = edit.xml_text(xml, "Overview", "a & b")
        self.assertEqual(out, "<C>\n  <Overview>a &amp; b</Overview>\n  <Icon/>\n</C>\n")
        self.assertIn("<Icon>x</Icon>", edit.xml_text(xml, "Icon", "x"))
        with self.assertRaises(edit.EditError):
            edit.xml_text(xml, "Missing", "x")

    def test_ruby_string(self):
        rb = 'class A\n  desc "old"\n  sha256 "keep"  # comment\nend\n'
        out = edit.ruby_string(rb, "desc", 'say "hi" #{x}')
        self.assertEqual(out, 'class A\n  desc "say \\"hi\\" \\#{x}"\n  sha256 "keep"  # comment\nend\n')

    def test_html(self):
        page = '<head>\n<title>old</title>\n<meta name="description" content="old">\n</head>\n'
        out = edit.html_meta(edit.html_title(page, "a < b"), "description", 'say "x"')
        self.assertEqual(out, '<head>\n<title>a &lt; b</title>\n<meta name="description" content="say &quot;x&quot;">\n</head>\n')

    def test_marker_block(self):
        text = "a:\n  # BEGIN channels:x\n  old\n  # END channels:x\nb: 1\n"
        out = edit.marker_block(text, "x", ["k: 1", "", "l: 2"])
        self.assertEqual(out, "a:\n  # BEGIN channels:x\n  k: 1\n\n  l: 2\n  # END channels:x\nb: 1\n")
        self.assertEqual(edit.marker_block(out, "x", ["k: 1", "", "l: 2"]), out)

    def test_image_ref_digest(self):
        img = "ghcr.io/o/p"
        same, reset = edit.image_ref(f"image: {img}:1.0.0@sha256:abc\n", img, "1.0.0")
        self.assertEqual((same, reset), (f"image: {img}:1.0.0@sha256:abc\n", False))
        new, reset = edit.image_ref(f"image: {img}:1.0.0@sha256:abc\n", img, "1.1.0")
        self.assertEqual(new, f"image: {img}:1.1.0@sha256:REPLACE_WITH_RELEASE_DIGEST\n")
        self.assertTrue(reset)


if __name__ == "__main__":
    unittest.main()
