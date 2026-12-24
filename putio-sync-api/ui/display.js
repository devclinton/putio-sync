// Display formats (Tasks/51): how this browser shows clock times, dates and file sizes.
// Saved in localStorage like the appearance setting (theme.js); nothing reaches the daemon.
// Every choice defaults to what the UI showed before ("auto", "binary"). format.js reads it.
// Safe without a window or storage (node tests): the choice then lives in memory only.

const KEY = "putio-sync.display";

/** The allowed values of each choice; the first is the default. */
export const CHOICES = {
  clock: ["auto", "12", "24"],
  date: ["auto", "iso"],
  size: ["binary", "decimal"],
};

const defaults = () => Object.fromEntries(Object.entries(CHOICES).map(([k, v]) => [k, v[0]]));

/** `v` with every unknown or missing choice replaced by its default. */
function clean(v) {
  const out = defaults();
  if (v && typeof v === "object" && !Array.isArray(v)) {
    for (const k of Object.keys(CHOICES)) if (CHOICES[k].includes(v[k])) out[k] = v[k];
  }
  return out;
}

function read() {
  try {
    return clean(JSON.parse(globalThis.localStorage.getItem(KEY)));
  } catch {
    return defaults(); // no storage, blocked, or not JSON
  }
}

let current = read();

/** The current choices (a copy). */
export function get() {
  return { ...current };
}

/** Change some choices: invalid ones go back to the default, the result is saved, and
 * `displaychange` fires on the document. */
export function set(change) {
  current = clean({ ...current, ...change });
  try {
    globalThis.localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    // not remembered, still applied
  }
  if (typeof document !== "undefined" && typeof CustomEvent !== "undefined") {
    document.dispatchEvent(new CustomEvent("displaychange", { detail: get() }));
  }
}

/** Read the saved choices again (another tab changed them; tests). */
export function reload() {
  current = read();
}

/** Back to the defaults in memory, leaving storage alone (tests). */
export function reset() {
  current = defaults();
}
