// Feature 073: what the Status page says while the download folder guard holds the queue.
// Pure (no DOM), so the node tests can check the wording and the ranking.

/** The fix for each hold reason; the folder's path is put in */
const FIX = {
  missing: (path) => `${path} does not exist. Mount the share or check the container's volume for this path; putio-sync does not create it.`,
  marker: (path) => `${path} has no .putio-sync-folder file, so it may be an empty stand-in for a share that is not mounted. If it is the right folder, choose Use this folder. If not, mount the share.`,
  unwritable: (path) => `${path} can't be written to. Check its permissions, or whether the disk is mounted read-only.`,
  timeout: (path) => `${path} did not answer in time. The share is not responding; check the NAS or the network.`,
};

/**
 * The Status headline for a held download folder, from the whole GET /status answer, or
 * null: while the folder is available (or the daemon is too old to say), and while the
 * database is unavailable, which outranks it. Above every other headline otherwise.
 * `{ text, fix, confirm }`: `confirm` is true when **Use this folder** can end the hold.
 */
export function folderHeadline(s) {
  const folder = s && s.download_folder;
  if (!folder || folder.state !== "held") return null;
  if ((s.reachability || {}).database !== "ok") return null;
  const path = folder.path || "";
  const fix = FIX[folder.reason] ? FIX[folder.reason](path) : `${path} is not available.`;
  return { text: "Downloads held: the download folder is not available", fix, confirm: folder.reason === "marker" };
}

/** Why Use this folder failed, from the API's error code */
export function confirmError(e) {
  if (e && e.status === 404) return "The folder does not exist. Mount the share or check the path; putio-sync does not create it.";
  if (e && e.status === 409) return "The folder can't be written to, so the .putio-sync-folder file was not made. Check its permissions.";
  return (e && e.error) || "Could not use this folder.";
}

/**
 * Settings asks before saving a new download folder while the marker rule is on, so the
 * new folder gets its .putio-sync-folder file and the queue is not held by the change
 */
export function needsFolderConfirm(body, data) {
  const dir = (body.target_directory || "").trim();
  if (!dir || dir === (data.target_directory || "").trim()) return false;
  return (body.require_folder_marker ?? data.require_folder_marker) !== false;
}
