// Plan 60: the Tidy folders card (`[download.layout]`). Plain functions with no DOM, so
// tests/ui/layout.test.mjs can run them under `node --test`.

const DEFAULTS = { tv: false, tv_folder: "TV Shows", movies: false, movies_folder: "Movies" };

/** The layout of a GET /settings/download body; a daemon that sends none shows it off */
export const layoutOf = (download) => ({ ...DEFAULTS, ...((download && download.layout) || {}) });

/** The `layout` a save sends: the switches, and the folders trimmed */
export const layoutBody = (row) => ({
  tv: Boolean(row.tv),
  tv_folder: String(row.tv_folder ?? "").trim(),
  movies: Boolean(row.movies),
  movies_folder: String(row.movies_folder ?? "").trim(),
});

const where = (folder) => folder || "the download folder";

/** "TV in TV Shows, movies in Movies", or "off" */
export function describeLayout(layout) {
  const parts = [];
  if (layout.tv) parts.push(`TV in ${where(layout.tv_folder)}`);
  if (layout.movies) parts.push(`movies in ${where(layout.movies_folder)}`);
  return parts.join(", ") || "off";
}

const under = (folder, path) => (folder ? `${folder.replace(/[\\/]+$/, "")}/${path}` : path);

/** Where an episode and a film would land, for the kinds that are on */
export function layoutExamples(layout) {
  const lines = [];
  if (layout.tv) lines.push(under(layout.tv_folder, "Some Show/Season 01/Some Show - S01E02.mkv"));
  if (layout.movies) lines.push(under(layout.movies_folder, "A Film (2019)/A Film (2019).mkv"));
  return lines;
}
