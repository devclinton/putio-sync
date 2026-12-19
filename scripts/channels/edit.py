"""Owned-key editors (research R8).

Each function takes a file's text and returns it with one key replaced.
Everything else stays byte-for-byte, so comments and layout survive. They
raise EditError when the key is missing or appears more than once.
"""
import html
import json
import re
import textwrap
from xml.sax.saxutils import escape as xml_escape


class EditError(Exception):
    pass


# ---------------------------------------------------------------- YAML

_PLAIN_BAD_START = set("!&*-?{}[],#|>@`\"'%:")
_YAML_SPECIAL = re.compile(
    r"(?i)[-+]?(\d[\d_]*|\d[\d_]*\.\d*|\.\d+)([eE][-+]?\d+)?|0x[0-9a-f]+|0o[0-7]+|[-+]?\.(inf|nan)"
    r"|true|false|yes|no|y|n|on|off|null|~|\d+(:\d+)+")


def yaml_quote(value, style=None):
    """A YAML scalar for `value`: in `style` (' or ") when given, else plain
    when that is safe, else double-quoted."""
    if style == "'":
        return "'" + value.replace("'", "''") + "'"
    if style == '"' or not _plain_ok(value):
        return json.dumps(value, ensure_ascii=False)
    return value


def _plain_ok(v):
    if not v or v != v.strip() or "\n" in v or v[0] in _PLAIN_BAD_START:
        return False
    if ": " in v or " #" in v or v.endswith(":") or "\t" in v:
        return False
    return not _YAML_SPECIAL.fullmatch(v)


def _indent(line):
    return len(line) - len(line.lstrip(" "))


def _content(line):
    s = line.strip()
    return s and not s.startswith("#")


def _key_re(key):
    return re.compile(r"^( *)(" + re.escape(key) + r"|\"" + re.escape(key) + r"\"|'" + re.escape(key) + r"')\s*:(?=\s|$)")


def _block_end(lines, i):
    """Index after the value of the key on line i: deeper lines, and a
    sequence at the same indent."""
    ind = _indent(lines[i])
    j, last = i + 1, i + 1
    while j < len(lines):
        line = lines[j]
        if not line.strip():
            j += 1
            continue
        k = _indent(line)
        if k > ind or (k == ind and line.lstrip(" ").startswith("- ") and _value_part(lines[i]) == ""):
            j += 1
            last = j
            continue
        break
    return last


def _value_part(line):
    m = re.match(r"^ *(?:\"[^\"]*\"|'[^']*'|[^:#]+?)\s*:(.*)$", line.rstrip("\n"))
    return m.group(1).strip() if m else ""


def find_key(lines, path):
    """Line index of a dotted YAML path (a.b.c), mapping keys only."""
    start, end, parent = 0, len(lines), -1
    found = None
    for key in path.split("."):
        rx = _key_re(key)
        child = None
        found = None
        for i in range(start, end):
            line = lines[i]
            if not _content(line):
                continue
            ind = _indent(line)
            if ind <= parent:
                break
            if child is None:
                child = ind
            if ind != child:
                continue
            if rx.match(line):
                if found is not None:
                    raise EditError(f"`{path}` appears more than once")
                found = i
        if found is None:
            raise EditError(f"`{path}` not found")
        parent = _indent(lines[found])
        start, end = found + 1, _block_end(lines, found)
    return found


def _split(text):
    return text.splitlines(keepends=True)


def _key_text(line):
    m = re.match(r"^( *(?:\"[^\"]*\"|'[^']*'|[^:#]+?)\s*:)", line)
    return m.group(1)


def yaml_scalar(text, path, value):
    """Replace a scalar, keeping its quote style."""
    lines = _split(text)
    i = find_key(lines, path)
    end = _block_end(lines, i)
    old = _value_part(lines[i])
    style = old[0] if old[:1] in ("'", '"') else None
    nl = "\n" if lines[end - 1].endswith("\n") else ""
    new = f"{_key_text(lines[i])} {yaml_quote(value, style)}{nl}"
    return "".join(lines[:i] + [new] + lines[end:])


def yaml_block(text, path, value, width=88):
    """Replace a block scalar, keeping its indicator (| |- > >-). A plain or
    quoted scalar becomes `|-`. `value` is the final string; for folded
    styles each line is re-wrapped at `width`."""
    lines = _split(text)
    i = find_key(lines, path)
    end = _block_end(lines, i)
    ind = _indent(lines[i])
    old = _value_part(lines[i])
    indicator = old if re.fullmatch(r"[|>][-+]?", old) else "|-"
    body_ind = ind + 2
    for line in lines[i + 1:end]:
        if line.strip():
            body_ind = _indent(line)
            break
    pad = " " * body_ind
    value = value.rstrip("\n") if indicator.endswith("-") else value.rstrip("\n") + "\n"
    if indicator.startswith("|"):
        body = value.rstrip("\n").split("\n")
    else:
        body = _fold(value.rstrip("\n"), width - body_ind)
    out = [f"{_key_text(lines[i])} {indicator}\n"]
    out += [(pad + b if b else "") + "\n" for b in body]
    return "".join(lines[:i] + out + lines[end:])


def _fold(value, width):
    out = []
    for token in re.split(r"(\n+)", value):
        if not token:
            continue
        if token.startswith("\n"):
            out += [""] * len(token)
        else:
            out += textwrap.wrap(token, width, break_long_words=False, break_on_hyphens=False) or [""]
    return out


def yaml_list(text, path, items):
    """Replace a block sequence of scalars, keeping its item indent."""
    lines = _split(text)
    i = find_key(lines, path)
    end = _block_end(lines, i)
    ind = _indent(lines[i])
    item_ind = None
    for line in lines[i + 1:end]:
        if line.lstrip(" ").startswith("- "):
            item_ind = _indent(line)
            break
    if item_ind is None:
        item_ind = ind + 2
    if not items:
        out = [f"{_key_text(lines[i])} []\n"]
    else:
        out = [f"{_key_text(lines[i])}\n"] + [f"{' ' * item_ind}- {yaml_quote(v)}\n" for v in items]
    return "".join(lines[:i] + out + lines[end:])


# ---------------------------------------------------------------- others

def xml_text(text, tag, value):
    """Replace one element's text (<Tag>…</Tag> or <Tag/>)."""
    rx = re.compile(r"<" + tag + r"(?:>(.*?)</" + tag + r">|\s*/>)", re.S)
    matches = rx.findall(text)
    if len(matches) != 1:
        raise EditError(f"<{tag}> found {len(matches)} times, expected once")
    return rx.sub(lambda m: f"<{tag}>{xml_escape(value)}</{tag}>", text, count=1)


def ruby_string(text, method, value):
    """Replace the string in a `method "…"` line (Homebrew formula)."""
    rx = re.compile(r'^(\s*' + re.escape(method) + r'\s+)"((?:[^"\\]|\\.)*)"', re.M)
    if len(rx.findall(text)) != 1:
        raise EditError(f'`{method} "…"` not found exactly once')
    esc = value.replace("\\", "\\\\").replace('"', '\\"').replace("#{", "\\#{")
    return rx.sub(lambda m: m.group(1) + '"' + esc + '"', text, count=1)


def html_title(text, value):
    rx = re.compile(r"<title>(.*?)</title>", re.S)
    if len(rx.findall(text)) != 1:
        raise EditError("<title> not found exactly once")
    return rx.sub(lambda m: "<title>" + html.escape(value, quote=False) + "</title>", text, count=1)


def html_meta(text, name, value):
    rx = re.compile(r'(<meta\s+name="' + re.escape(name) + r'"\s+content=")([^"]*)(")')
    if len(rx.findall(text)) != 1:
        raise EditError(f'<meta name="{name}"> not found exactly once')
    return rx.sub(lambda m: m.group(1) + html.escape(value, quote=True) + m.group(3), text, count=1)


def html_meta_value(text, name):
    m = re.search(r'<meta\s+name="' + re.escape(name) + r'"\s+content="([^"]*)"', text)
    return html.unescape(m.group(1)) if m else None


def marker_block(text, name, body):
    """Replace the lines between `BEGIN channels:<name>` and
    `END channels:<name>` comments, indenting `body` like the BEGIN line."""
    lines = _split(text)
    begin = [i for i, l in enumerate(lines) if f"BEGIN channels:{name}" in l]
    end = [i for i, l in enumerate(lines) if f"END channels:{name}" in l]
    if len(begin) != 1 or len(end) != 1 or end[0] < begin[0]:
        raise EditError(f"markers BEGIN/END channels:{name} not found exactly once")
    pad = " " * _indent(lines[begin[0]])
    new = [(pad + b if b else "") + "\n" for b in body]
    return "".join(lines[:begin[0] + 1] + new + lines[end[0]:])


def image_ref(text, image, version):
    """Point every `image:tag[@digest]` reference at `version`. A digest is
    kept when the tag already matches, else replaced by a placeholder.
    Returns (text, digest_reset)."""
    rx = re.compile(re.escape(image) + r":([0-9][0-9A-Za-z.+-]*)(@sha256:[0-9A-Za-z_]+)?")
    if not rx.search(text):
        raise EditError(f"no {image}:<tag> reference")
    reset = False

    def sub(m):
        nonlocal reset
        tag, digest = m.group(1), m.group(2)
        if digest and tag != version:
            digest = "@sha256:REPLACE_WITH_RELEASE_DIGEST"
            reset = True
        return f"{image}:{version}{digest or ''}"

    return rx.sub(sub, text), reset
