// The Library check's words (feature 063), apart from the page so they can be tested:
// the sections in the order shown, each kind's one fix, and a row's reason.

/** Kind → title, what it means, and the fix's verb (null: nothing to apply) */
export const KINDS = [
  { kind: "not_downloaded", title: "On Put.io, not downloaded", about: "On Put.io with no download here, and no rule, filter or file choice leaves it out.", fix: "download", verb: "Download" },
  { kind: "incomplete", title: "Incomplete on disk", about: "The download failed or stopped, or the file on disk isn't the size Put.io has.", fix: "requeue", verb: "Queue again" },
  { kind: "failed_check", title: "Failing the integrity check", about: "The file on disk doesn't match Put.io's checksum, or couldn't be read.", fix: "requeue", verb: "Queue again" },
  { kind: "left_on_putio", title: "Downloaded, still on Put.io", about: "Delete after download is on and the file is here in full, yet Put.io still has it.", fix: "delete_putio", verb: "Delete from Put.io", danger: true },
  { kind: "gone_from_putio", title: "Downloaded, gone from Put.io", about: "The file is here but Put.io no longer has it, so it can't be downloaded again. Nothing to fix; delete the local file on the Local files page if you don't want it.", fix: null },
  { kind: "arr_waiting", title: "Waiting for Radarr or Sonarr", about: "Finished here over a day ago and still in the download folder, so the app hasn't imported it.", fix: null },
];

const REASONS = {
  queue_failed: "The download failed",
  stopped: "The download stopped part-way",
  wrong_size: "Not the size Put.io has",
  mismatch: "Doesn't match Put.io's checksum",
  unreadable: "Couldn't be read for its check",
  gave_up: "Downloading it again didn't fix it",
};

/** A row's reason in words; "" for none */
export const reasonText = (row) => REASONS[row.reason] || "";

/** Rows of the snapshot grouped by kind, in page order, empty kinds left out */
export function sections(snapshot) {
  const rows = snapshot?.rows || [];
  return KINDS.map((k) => ({ ...k, rows: rows.filter((r) => r.kind === k.kind), total: snapshot?.counts?.[k.kind] ?? 0 })).filter((s) => s.total > 0 || s.rows.length > 0);
}

/** The keys a fix request may carry: rows of this kind that offer `fix`, at most `max` */
export function fixable(section, keys, max = 200) {
  const ok = new Set(section.rows.filter((r) => r.fix === section.fix).map((r) => r.key));
  return keys.filter((k) => ok.has(k)).slice(0, max);
}
