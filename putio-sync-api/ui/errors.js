// Usage and error reports (feature 072): a classic script after theme.js, so script load
// failures in later tags are caught. Pages call globalThis.putioReport({type, name}); this
// file batches the events and posts them to the daemon's own /ui-events. The daemon drops
// them unless the answer to the usage question is Yes, so the browser always reports.
// Only names from fixed lists, file names of UI scripts and line numbers are sent.
(function () {
  var TOKEN_KEY = "putio-sync.token";
  var BATCH = 10; // send at this many queued events
  var CAP = 20; // the daemon takes at most 20 per request
  var DELAY_MS = 30000;
  var queue = [];
  var seen = {};
  var timer = false;
  var csrf = null;

  /** `/assets/<name>.js` of a same-origin URL without query or hash, else null */
  function fileName(url, origin) {
    try {
      var u = new URL(url, origin);
      if (u.origin !== origin) return null;
      var m = /^\/assets\/(.+\.js)$/.exec(u.pathname);
      return m && m[1].indexOf("i18n/") !== 0 ? m[1] : null;
    } catch (e) {
      return null;
    }
  }

  function signature(e) {
    return [e.kind, e.name, e.file, e.line].join("|");
  }

  function token() {
    try {
      return globalThis.localStorage.getItem(TOKEN_KEY);
    } catch (e) {
      return null;
    }
  }

  async function headers() {
    var h = { "Content-Type": "application/json" };
    var t = token();
    if (t) {
      // A template, not a "Bearer " string literal: scripts/i18n-extract.mjs would put that in en.json
      h.Authorization = `Bearer ${t}`;
    } else {
      if (csrf === null) {
        try {
          var res = await globalThis.fetch("/auth/status", { headers: { Accept: "application/json" } });
          var body = res.ok ? await res.json() : {};
          // Only a real token is kept; none (not signed in yet, or a failed call) is asked again
          csrf = (body && body.user && body.user.csrf) || null;
        } catch (e) {
          csrf = null;
        }
      }
      if (csrf) h["X-CSRF-Token"] = csrf;
    }
    return h;
  }

  async function flush() {
    timer = false;
    if (!queue.length) return;
    var batch = queue.splice(0, CAP);
    try {
      var res = await globalThis.fetch("/ui-events", {
        method: "POST",
        keepalive: true,
        headers: await headers(),
        body: JSON.stringify({ events: batch }),
      });
      if (res && (res.status === 401 || res.status === 403)) {
        csrf = null; // a new sign-in issues a new token
        queue = batch.concat(queue).slice(0, CAP);
      }
    } catch (e) {
      // Dropped: a report is never worth a retry loop
    }
  }

  function schedule() {
    if (queue.length >= BATCH) {
      flush();
    } else if (!timer && queue.length) {
      timer = true;
      globalThis.setTimeout(flush, DELAY_MS);
    }
  }

  /** Never throws */
  function report(event) {
    try {
      if (!event || typeof event !== "object") return;
      if (event.type === "error") {
        var sig = signature(event);
        if (seen[sig]) return;
        seen[sig] = true;
      }
      if (queue.length >= CAP) return;
      queue.push(event);
      schedule();
    } catch (e) {
      // ignore
    }
  }

  function errorEvent(kind, name, file, line, message) {
    return {
      type: "error",
      kind: kind,
      name: name || "Error",
      file: file || "",
      line: line > 0 ? Math.floor(line) : 0,
      message: String(message == null ? "" : message).slice(0, 500),
    };
  }

  function origin() {
    return globalThis.location.origin;
  }

  function onError(ev) {
    try {
      var target = ev && ev.target;
      var tag = target && target.tagName;
      if (!ev.error && (tag === "SCRIPT" || tag === "LINK")) {
        var file = fileName(target.src || target.href || "", origin());
        report(errorEvent("load", "Error", file, 0, "load failed"));
        return;
      }
      var err = ev.error;
      var name = err && err.name;
      var kind = name === "SyntaxError" ? "load" : "uncaught";
      report(errorEvent(kind, name, fileName(ev.filename || "", origin()), ev.lineno, (err && err.message) || ev.message));
    } catch (e) {
      // ignore
    }
  }

  function onRejection(ev) {
    try {
      var r = ev && ev.reason;
      report(errorEvent("rejection", r && r.name, "", 0, r && r.message));
    } catch (e) {
      // ignore
    }
  }

  /** A dynamic import() that rejects fires no window event; its catch handler calls this.
   * `file` is the asset path under /assets/ (e.g. "pages/settings.js"). Same gate as every
   * report: the daemon drops it unless the answer is Yes. Never throws. */
  function reportLoad(file, err) {
    report(errorEvent("load", (err && err.name) || "Error", file, 0, (err && err.message) || "load failed"));
  }

  globalThis.putioReport = report;
  globalThis.putioReportLoad = reportLoad;
  globalThis.addEventListener("error", onError, true);
  globalThis.addEventListener("unhandledrejection", onRejection);
  if (globalThis.document) {
    globalThis.document.addEventListener("visibilitychange", function () {
      if (globalThis.document.visibilityState === "hidden") flush();
    });
  }
  if (globalThis.__putioReportTesting) {
    globalThis.__putioReportTest = {
      fileName: fileName,
      signature: signature,
      flush: flush,
      get queue() {
        return queue;
      },
    };
  }
})();
