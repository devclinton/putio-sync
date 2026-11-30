// Which cloud provider this install uses and what it can do (feature 069), from /status
// (`provider: {name, label, capabilities}`). A control for something the provider cannot
// do is switched off with the reason as its tooltip; the server refuses the call as well.

import { get } from "./api.js";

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

let loaded = null;

/** The provider from /status, asked for once; null when the status can't be read */
export function loadProvider() {
  loaded ||= get("/status")
    .then((status) => status.provider || null)
    .catch(() => ((loaded = null), null));
  return loaded;
}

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
