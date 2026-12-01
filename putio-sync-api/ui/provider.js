// Which cloud provider this install uses and what it can do (feature 069), from /status
// (`provider: {name, label, capabilities}`). A control for something the provider cannot
// do is switched off with the reason as its tooltip; the server refuses the call as well.
// Feature 071: every provider in use (`providers`, the default first), the provider a
// row belongs to, and the lines of the Settings › Providers card. No DOM, so it is
// tested with node.

import { get } from "./api.js";
import { bytes } from "./format.js";

/** The tooltip of a control the provider cannot serve */
export const NOT_AVAILABLE = "Not available with this provider.";

/**
 * Whether `provider` has `feature` (a capability name such as "folders" or "upload").
 * A server that names no provider is an older one, on Put.io, which has them all.
 */
export function has(provider, feature) {
  const capabilities = provider && provider.capabilities;
  return !capabilities || capabilities[feature] !== false;
}

let status = null;

/** /status, asked for once; null when it can't be read (and asked again next time) */
const loadStatus = () => (status ||= get("/status").catch(() => ((status = null), null)));

/** The default provider from /status; null when the status can't be read */
export function loadProvider() {
  return loadStatus().then((s) => (s && s.provider) || null);
}

/** Every provider in use, the default first; an older server's one provider; or none */
export function loadProviders() {
  return loadStatus().then((s) => providersOf(s));
}

/** The providers a /status answer lists */
export function providersOf(s) {
  if (!s) return [];
  if (Array.isArray(s.providers) && s.providers.length) return s.providers;
  return s.provider ? [s.provider] : [];
}

/** More than one provider in use: rows say whose they are, and lists can be filtered */
export const several = (providers) => Array.isArray(providers) && providers.length > 1;

/**
 * The provider a row (a transfer, a file, a queue item) belongs to: the one its
 * `provider` field names, else `fallback` (the default one). Rows carry the field only
 * when several providers are in use.
 */
export function providerOf(providers, row, fallback = null) {
  const name = row && row.provider;
  return (name && (providers || []).find((p) => p.name === name)) || fallback;
}

/** The name people know a row's provider by, or null for a row that names none */
export function providerLabel(providers, row) {
  const name = row && row.provider;
  if (!name) return null;
  const known = (providers || []).find((p) => p.name === name);
  return known ? known.label : name;
}

/** Rows of `list` that belong to the provider named `name`; all of them for "" */
export const onProvider = (list, name) => (name ? list.filter((r) => r.provider === name) : list);

/** Switch `controls` off, with the reason as their tooltip, when `provider` lacks `feature` */
export function gate(provider, feature, ...controls) {
  if (has(provider, feature)) return true;
  for (const control of controls) {
    if (!control) continue;
    control.disabled = true;
    control.title = NOT_AVAILABLE;
  }
  return false;
}

const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

/** Where a row of GET /providers stands, in a few words */
export function standing(row) {
  if (!row.signed_in) return "Not signed in";
  if (row.switched_off) return "Signed in, switched off";
  // Whole sentences, so each can be translated (feature 051)
  if (row.default && row.in_use) return row.renewed ? "Default provider · token renewed automatically" : "Default provider";
  if (row.default) return row.renewed ? "Default provider · restart to use it · token renewed automatically" : "Default provider · restart to use it";
  if (row.in_use) return row.renewed ? "In use · token renewed automatically" : "In use";
  return row.renewed ? "Signed in · restart putio-sync to use it · token renewed automatically" : "Signed in · restart putio-sync to use it";
}

/**
 * The lines of GET /providers/:name/usage. A provider without a storage quota
 * (Real-Debrid) says so, and what it limits instead.
 */
export function usageLines(usage) {
  if (!usage) return [];
  const lines = [];
  const q = usage.quota;
  lines.push(q ? `${bytes(q.used)} of ${bytes(q.size)} used, ${bytes(q.free)} free` : "No storage quota");
  const running = usage.active_transfers;
  if (running != null) {
    lines.push(usage.transfer_limit != null ? `${running} of ${usage.transfer_limit} torrents running` : `${plural(running, "torrent", "torrents")} running`);
  }
  const days = usage.premium_days;
  if (days != null) lines.push(days > 0 ? `Premium: ${plural(days, "day", "days")} left` : "No premium time left");
  return lines;
}
