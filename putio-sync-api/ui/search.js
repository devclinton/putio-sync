// Release search (feature 068): the words and choices of the Search page, with no DOM so
// node can test them. Results come from the user's own Prowlarr or Jackett through
// /api/v1/search; a result is named by an opaque id, never by its link.

/** Longest query the server takes */
export const MAX_QUERY = 200;

/** The API path of a search for `text`, or null when there is nothing to search for */
export function searchPath(text) {
  const q = String(text || "").trim().slice(0, MAX_QUERY);
  return q ? `/search?q=${encodeURIComponent(q)}` : null;
}

/** The badge of a release check answer: `{tone, text, title, note?}`; null before it was asked */
export function verdict(check) {
  if (!check) return null;
  switch (check.verdict) {
    case "passed":
      return { tone: "ok", text: "Passed", title: "The release check found nothing wrong." };
    case "rejected": {
      const why = check.reason || "The release check rejected this result.";
      return { tone: check.dry_run ? "warn" : "bad", text: "Rejected", title: why, note: check.dry_run ? "Dry run: it would still be added." : null };
    }
    case "off":
      return { tone: "", text: "Check is off", title: "The release check is off, or does not cover this folder." };
    default:
      return { tone: "warn", text: "Unknown", title: "The file list is not known before adding, so only the name was checked." };
  }
}

/** Why a result has no Add button, by how it would be added; null when it can be added */
export function notAddable(via) {
  if (via === "other_host") return "Its download link points away from your search server, so it is not fetched.";
  if (via === "none") return "The indexer gave no magnet link, info hash or download link.";
  return null;
}

/** What Add does with a result, by how it would be added */
export function addHint(via, canUpload) {
  if (via === "link") {
    return canUpload
      ? "Fetches the .torrent from your search server and uploads it. The indexer counts this as a download."
      : "Fetches the link from your search server. This provider takes magnet links only, so a .torrent file is refused.";
  }
  if (via === "hash") return "Adds a magnet link made from the info hash.";
  return "Adds the magnet link.";
}

/** The folder choices: the default, then each top-level folder by name */
export function folderChoices(items) {
  const folders = (items || [])
    .filter((f) => f && (f.file_type === "FOLDER" || f.content_type === "application/x-directory"))
    .map((f) => ({ value: String(f.id), label: String(f.name) }))
    .sort((a, b) => a.label.localeCompare(b.label));
  return [{ value: "0", label: "Default folder" }, ...folders];
}

/** The body of a check or add call for result `id` into folder `parent` ("0" is the default) */
export function pick(id, parent, force = false) {
  const body = { id };
  if (parent && parent !== "0") body.parent_id = /^\d+$/.test(parent) ? Number(parent) : parent;
  if (force) body.force = true;
  return body;
}

/** Seeders and peers as one cell: "12 / 3", with a dash for what the indexer left out */
export function swarm(seeders, leechers) {
  const n = (v) => (v == null ? "—" : String(v));
  return seeders == null && leechers == null ? "—" : `${n(seeders)} / ${n(leechers)}`;
}

/** A feed's publish time (seconds since 1970) as the ISO text `relative()` reads; null when
 *  the feed gave none or one that is no date. */
export function publishedIso(secs) {
  const n = Number(secs);
  if (secs == null || !Number.isFinite(n) || n <= 0) return null;
  const d = new Date(n * 1000);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}
