// Remembered sort order (Tasks/52): each list page keeps the sort last chosen on it, in
// this browser, like the appearance (theme.js). The address still wins: a link with
// `sort=` shows that order. The filter is not remembered: a filter left on from another
// day would hide files with nothing on screen to say why.
// No DOM here, so tests/ui/listprefs.test.mjs runs it in node.

import { formatSort, parseSort } from "./query.js";

const key = (list) => `putio-sync.sort.${list}`;

/** The sort remembered for `list`, if it names one of `keys`; else null */
export function recall(list, keys) {
  try {
    return parseSort(globalThis.localStorage.getItem(key(list)), keys);
  } catch {
    return null; // no storage, or blocked
  }
}

/** Remember `sort` for `list`; null (the default order) forgets it */
export function remember(list, sort) {
  try {
    if (sort) globalThis.localStorage.setItem(key(list), formatSort(sort));
    else globalThis.localStorage.removeItem(key(list));
  } catch {
    // not remembered, still applied
  }
}
