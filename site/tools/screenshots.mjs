// Capture the web UI for the project site, the README and the store listings
// (features 054 and 075). Runs the mock_ui example (a mocked Put.io and a seeded temp
// database, so no account or token is used) under libfaketime, with the browser clock
// fixed too, so a second run with no UI change writes nothing.
//
//   make screenshots          # capture, write changed images and the manifest
//   make screenshots-check    # capture, write nothing, exit 1 if anything would change
//   node site/tools/screenshots.mjs [--check] [--only <page>]
//
// The shots are listed in site/tools/shots.json. Images go to site/screenshots/ as
// <page>-<size>-<theme>.png and .webp, with site/screenshots/manifest.json.
// Needs cwebp (brew install webp) and libfaketime (brew install libfaketime); on Linux
// set FAKETIME_LIB to libfaketime.so.1. MOCK_UI can name a prebuilt mock_ui binary.
// Exit codes: 0 done, 1 --check found changes, 2 a precondition or a page failed.
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, copyFileSync, writeFileSync } from "node:fs";
import { tmpdir, platform, release } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const out = join(root, "site/screenshots");
const INSTANT = "2026-06-01T12:00:00Z";
// The browser reads the clock a minute after the server started, so "just now" and
// "1 min ago" read the same on every run
const BROWSER_NOW = new Date(Date.parse(INSTANT) + 60_000);
const sizes = { desktop: { width: 1280, height: 800 }, phone: { width: 390, height: 844 } };
const themes = ["light", "dark"];
// The pages with a tour (putio-sync-api/ui/tour_content.js)
const TOURS = ["status", "active", "queue", "putio", "files", "transfers", "search", "history", "stats", "doctor", "library", "logs", "settings"];

const args = process.argv.slice(2);
const check = args.includes("--check");
const onlyAt = args.indexOf("--only");
const only = onlyAt >= 0 ? args[onlyAt + 1] : null;

function fail(message) {
  console.error(`screenshots: ${message}`);
  process.exit(2);
}

// ---- Preconditions ------------------------------------------------------------------

function which(cmd) {
  try {
    execFileSync("sh", ["-c", `command -v ${cmd}`], { stdio: "pipe" });
    return true;
  } catch {
    return false;
  }
}

function fakeTimeLib() {
  if (process.env.FAKETIME_LIB) return process.env.FAKETIME_LIB;
  if (platform() !== "darwin") return null;
  try {
    const prefix = execFileSync("brew", ["--prefix", "libfaketime"], { encoding: "utf8" }).trim();
    const lib = join(prefix, "lib/faketime/libfaketime.1.dylib");
    return existsSync(lib) ? lib : null;
  } catch {
    return null;
  }
}

if (!which("cwebp")) fail("cwebp not found: brew install webp");
const faketime = fakeTimeLib();
if (!faketime || !existsSync(faketime)) {
  fail(platform() === "darwin" ? "libfaketime not found: brew install libfaketime" : "libfaketime not found: set FAKETIME_LIB to libfaketime.so.1");
}
let chromium;
try {
  ({ chromium } = await import("playwright"));
} catch {
  fail("playwright not installed: cd site/tools && npm ci && npx playwright install chromium");
}

const shots = JSON.parse(readFileSync(join(here, "shots.json"), "utf8"));
const chosen = only ? shots.filter((s) => s.page === only) : shots;
if (!chosen.length) fail(`no shot named ${only}`);

// The binary, built before faking the clock: cargo itself must see the real time
function mockUi() {
  if (process.env.MOCK_UI) return process.env.MOCK_UI;
  try {
    execFileSync("cargo", ["build", "-q", "-p", "putio-sync-api", "--example", "mock_ui"], { cwd: root, stdio: "inherit" });
  } catch {
    fail("cargo build of mock_ui failed");
  }
  const target = process.env.CARGO_TARGET_DIR || join(root, "target");
  return join(target, "debug/examples/mock_ui");
}
const binary = mockUi();

// ---- Server -------------------------------------------------------------------------

// A neutral temp folder, so paths in the UI show no user or host names
function demoDir() {
  return mkdtempSync(join(tmpdir().startsWith("/tmp") ? tmpdir() : "/tmp", "putio-sync-demo-"));
}

function startServer(mode) {
  const demo = demoDir();
  const env = {
    ...process.env,
    TMPDIR: demo,
    // The wall clock stands still at INSTANT, so "ran 1 min ago" reads the same on every
    // run; the monotonic clock runs, so timers and retries still fire
    FAKETIME: INSTANT.replace("T", " ").replace("Z", ""),
    FAKETIME_DONT_FAKE_MONOTONIC: "1",
    TZ: "UTC",
    RUST_LOG: "warn",
    // Answer the usage-stats question, so its card doesn't cover the page
    PUTIO_SYNC_USAGE_STATS: "0",
  };
  delete env.MOCK_SETUP;
  if (mode === "setup") env.MOCK_SETUP = "1";
  if (platform() === "darwin") {
    env.DYLD_INSERT_LIBRARIES = faketime;
    env.DYLD_FORCE_FLAT_NAMESPACE = "1";
  } else {
    env.LD_PRELOAD = faketime;
  }
  const server = spawn(binary, [], { cwd: root, env, stdio: ["ignore", "pipe", "inherit"] });
  const started = new Promise((resolve, reject) => {
    let text = "";
    const timer = setTimeout(() => reject(new Error(`mock_ui (${mode}) did not start in 60 s`)), 60_000);
    server.stdout.on("data", (chunk) => {
      text += chunk;
      const m = text.match(/Open (http:\/\/[^/\s]+)(\S*) and sign in with token: (\S+)/);
      if (m) {
        clearTimeout(timer);
        resolve({ origin: m[1], token: m[3] });
      }
    });
    server.on("exit", (code) => reject(new Error(`mock_ui (${mode}) exited with ${code}`)));
  });
  return {
    started,
    stop() {
      server.kill("SIGINT");
      rmSync(demo, { recursive: true, force: true });
    },
  };
}

// ---- Capture ------------------------------------------------------------------------

async function runAction(page, action) {
  // "until": click again until that selector shows, for a page that ignores a click
  // while it is still busy with the last one
  if (action.click && action.until) {
    for (let i = 0; ; i++) {
      await page.locator(action.click).first().click();
      try {
        await page.locator(action.until).first().waitFor({ state: "visible", timeout: 1_000 });
        break;
      } catch (e) {
        if (i === 9) throw e;
      }
    }
  } else if (action.click) await page.locator(action.click).first().click();
  if (action.fill) await page.locator(action.fill[0]).first().fill(action.fill[1]);
  if (action.wait) await page.locator(action.wait).first().waitFor({ state: "visible", timeout: 15_000 });
}

async function capture(browser, server, shot, size, theme, dir) {
  const context = await browser.newContext({ viewport: sizes[size], colorScheme: theme, deviceScaleFactor: 1, locale: "en-US", timezoneId: "UTC" });
  // Signed in, with every page tour already seen (feature 014)
  if (shot.mode === "app") {
    await context.addInitScript(([t, tours]) => {
      localStorage.setItem("putio-sync.token", t);
      localStorage.setItem("putio-sync.tours", JSON.stringify(Object.fromEntries(tours.map((p) => [p, 1]))));
    }, [server.token, TOURS]);
  }
  const page = await context.newPage();
  await page.clock.setFixedTime(BROWSER_NOW);
  try {
    await page.goto(`${server.origin}${shot.route}`);
    for (const action of shot.actions ?? []) await runAction(page, action);
    await page.locator(shot.ready).first().waitFor({ state: "visible", timeout: 15_000 });
    // Some pages poll, so the network may never go quiet; give it a moment, no more
    await page.waitForLoadState("networkidle", { timeout: 3_000 }).catch(() => {});
    await page.waitForFunction(() => !/Loading|Running the checks/.test(document.querySelector("main")?.innerText ?? ""), null, { timeout: 30_000 });
    await page.evaluate(() => document.fonts.ready);
    // No focus ring on whatever the page focused first
    await page.evaluate(() => {
      document.activeElement?.blur();
      window.scrollTo(0, 0);
    });
    const png = join(dir, `${shot.page}-${size}-${theme}.png`);
    await page.screenshot({
      path: png,
      animations: "disabled",
      caret: "hide",
      mask: (shot.mask ?? []).map((sel) => page.locator(sel)),
    });
    execFileSync("cwebp", ["-quiet", "-q", "80", "-metadata", "none", png, "-o", png.replace(/\.png$/, ".webp")]);
  } catch (e) {
    throw new Error(`${shot.page} (${size}, ${theme}) did not reach its ready state: ${e.message.split("\n")[0]}`);
  } finally {
    await context.close();
  }
}

// ---- Manifest -----------------------------------------------------------------------

// Files that may show a screenshot, and the channel a packaging folder stands for
function usedBy(file) {
  const places = [];
  const scan = (dir) => {
    for (const name of readdirSync(dir)) {
      if (name === "node_modules" || name.startsWith(".")) continue;
      const path = join(dir, name);
      if (statSync(path).isDirectory()) scan(path);
      else if (/\.(md|html|ya?ml|xml|toml|json)$/.test(name) && readFileSync(path, "utf8").includes(file)) places.push(path);
    }
  };
  for (const top of ["site/book/src", "packaging", "snap"]) if (existsSync(join(root, top))) scan(join(root, top));
  for (const single of ["README.md", "site/index.html"]) if (readFileSync(join(root, single), "utf8").includes(file)) places.push(join(root, single));
  return [...new Set(places.map((p) => {
    const rel = relative(root, p);
    const m = rel.match(/^packaging\/([^/]+)\//);
    return m ? m[1] : rel;
  }))].sort();
}

function version(cmd, argv, pattern) {
  try {
    const text = execFileSync(cmd, argv, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
    return (text.match(pattern) ?? [text.trim()])[0];
  } catch {
    return "unknown";
  }
}

function manifest(browserVersion) {
  const playwright = JSON.parse(readFileSync(join(here, "node_modules/playwright/package.json"), "utf8")).version;
  const os = platform() === "darwin" ? `macOS ${version("sw_vers", ["-productVersion"], /[\d.]+/)}` : `${platform()} ${release()}`;
  const list = [];
  for (const shot of shots) {
    for (const size of Object.keys(sizes)) {
      for (const theme of themes) {
        const file = `${shot.page}-${size}-${theme}.png`;
        list.push({ file, webp: file.replace(/\.png$/, ".webp"), page: shot.page, size, theme, state: shot.state, used_by: [...new Set([...usedBy(file), ...usedBy(file.replace(/\.png$/, ".webp"))])].sort() });
      }
    }
  }
  list.sort((a, b) => a.file.localeCompare(b.file));
  const made_with = { os, playwright, chromium: browserVersion, cwebp: version("cwebp", ["-version"], /[\d.]+/) };
  return JSON.stringify({ instant: INSTANT, made_with, shots: list }, null, 2) + "\n";
}

// ---- Run ----------------------------------------------------------------------------

const work = mkdtempSync(join(tmpdir(), "putio-sync-shots-"));
const servers = {};
let browser;
let failure;
try {
  for (const mode of new Set(chosen.map((s) => s.mode))) {
    servers[mode] = startServer(mode);
    Object.assign(servers[mode], await servers[mode].started);
  }
  browser = await chromium.launch();
  for (const shot of chosen) {
    for (const size of Object.keys(sizes)) {
      for (const theme of themes) await capture(browser, servers[shot.mode], shot, size, theme, work);
    }
  }
  // --only leaves the manifest alone: it describes the whole set
  if (!only) writeFileSync(join(work, "manifest.json"), manifest(browser.version()));
} catch (e) {
  failure = e;
} finally {
  await browser?.close().catch(() => {});
  for (const s of Object.values(servers)) s.stop();
}
if (failure) {
  rmSync(work, { recursive: true, force: true });
  fail(`${failure.message}; no files were changed`);
}

// Copy over a committed file only when its bytes differ
const changed = [];
let unchanged = 0;
for (const name of readdirSync(work).sort()) {
  const target = join(out, name);
  const fresh = readFileSync(join(work, name));
  if (existsSync(target) && readFileSync(target).equals(fresh)) {
    unchanged++;
    continue;
  }
  changed.push(name);
  if (!check) {
    mkdirSync(out, { recursive: true });
    copyFileSync(join(work, name), target);
  }
}
rmSync(work, { recursive: true, force: true });
for (const name of changed) console.log(`${check ? "would change" : "changed"}: site/screenshots/${name}`);
console.log(`screenshots: ${changed.length} changed, ${unchanged} unchanged`);
process.exit(check && changed.length ? 1 : 0);
