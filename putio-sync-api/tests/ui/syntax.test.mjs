// Every web UI script parses. Most pages are never imported by a test, so a
// stray bracket would otherwise only show up in the browser. Run with `node --test`.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const UI = fileURLToPath(new URL("../../ui", import.meta.url));

const scripts = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return scripts(path);
    return e.name.endsWith(".js") ? [path] : [];
  });

test("every UI script parses as a module", () => {
  const files = scripts(UI);
  assert.ok(files.length > 10, `found only ${files.length} scripts under ${UI}`);
  const broken = files
    .map((file) => {
      const run = spawnSync(process.execPath, ["--check", "--input-type=module"], {
        input: readFileSync(file, "utf8"),
        encoding: "utf8",
      });
      return run.status === 0 ? null : `${file}\n${run.stderr.split("\n").slice(0, 5).join("\n")}`;
    })
    .filter(Boolean);
  assert.deepEqual(broken, []);
});
