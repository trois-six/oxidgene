//! Collecting the mapping through a real browser.
//!
//! Cloudflare fronts geneanet.org and can decide, from a client's TLS and
//! HTTP/2 fingerprint, that a non-browser deserves an interactive challenge.
//! When it does, no cookie fixes it and no amount of politeness helps — a
//! standing challenge is not lifted by slowing down.
//!
//! The honest way through is not to look more like a browser. It is to *use*
//! one: the same requests, issued by a browser, on the user's own session,
//! against their own data — which is exactly what the media manager page does
//! when they click around it. Nothing is impersonated and no challenge is
//! defeated, because there is nothing to defeat.
//!
//! The desktop wizard opens a WebView on Geneanet and evaluates
//! [`ipc_collection`] inside it once the user has signed in, then
//! [`ipc_sizes`] and [`ipc_fetch`] for the media themselves. Same requests,
//! same session, nothing pasted anywhere.

/// Shared request helpers, so the console and IPC scripts cannot drift apart
/// on the one detail that matters: the `X-Requested-With` header, without which
/// every endpoint answers 403 with an HTML page even on a valid session.
///
/// A collection is hundreds of reads, and one lost would lose them all: what
/// was read is kept on the page, for [`ipc_collection`] to go on from there.
/// Nothing here waits: a page behind another window has its timers suspended,
/// and a pause kept here could last for ever. The application waits.
const HELPERS: &str = r"
  const reads = window.__oxidgeneReads || (window.__oxidgeneReads = new Map());
  const api = async (path) => {
    if (reads.has(path)) return reads.get(path);
    let r;
    try {
      r = await fetch(path, { headers: { 'X-Requested-With': 'XMLHttpRequest' } });
    } catch (_) {
      throw new Error(path + ' -> no answer');
    }
    if (!r.ok) throw new Error(path + ' -> HTTP ' + r.status);
    const body = await r.json().catch(() => { throw new Error(path + ' -> not JSON'); });
    reads.set(path, body);
    return body;
  };
  const pages = async (path, onPage) => {
    const out = [];
    for (let p = 1; ; p++) {
      const batch = await api(`${path}?page=${p}&per_page=100`);
      out.push(...batch);
      if (onPage) onPage(out.length);
      if (batch.length < 100) return out;
    }
  };
";

/// The multi-page pass, shared for the same reason as [`HELPERS`].
///
/// A deposit with several pages is listed in full by the bulk endpoint without
/// saying which page a link sits on, so those are probed until each deposit's
/// links are accounted for. Links cluster on page 1.
const LOCATE: &str = r"
  const locate = async (deposits, references, onProbe) => {
    const expected = {};
    const multi = new Set();
    for (const r of references) {
      expected[r.deposit.id] = (expected[r.deposit.id] || 0) + 1;
      if (r.deposit.views.length > 1) multi.add(r.deposit.id);
    }
    const view_references = {};
    let probes = 0;
    for (const id of multi) {
      const deposit = deposits.find((d) => d.id === id);
      if (!deposit) continue;
      let remaining = expected[id] || 0;
      for (const view of deposit.views) {
        if (remaining === 0) break;
        const found = await api(`/media/api/deposits/${id}/views/${view.id}/references`);
        probes += 1;
        if (onProbe) onProbe(probes, multi.size);
        if (found.length) {
          remaining -= found.length;
          view_references[id + ':' + view.id] = found;
        }
      }
    }
    return view_references;
  };
";

/// Fetches only the detail records that can reach the imported tree.
///
/// A detail failure costs that deposit its optional date/place metadata, never
/// its image or person links. Four concurrent browser requests keep the window
/// responsive without turning a large collection into a request burst.
const DETAILS: &str = r"
  const collectDetails = async (references, onDetail) => {
    const ids = [...new Set(references.map((r) => r.deposit.id))];
    const out = [];
    let next = 0;
    const worker = async () => {
      while (next < ids.length) {
        const id = ids[next++];
        try {
          out.push(await api(`/media/api/deposits/${id}`));
        } catch (_) {
          // Optional enrichment; the list record remains sufficient to import.
        }
        if (onDetail) onDetail(out.length, ids.length);
      }
    };
    await Promise.all(Array.from({ length: Math.min(4, ids.length) }, worker));
    return out;
  };
";

/// Bytes as base64, for an IPC message, which carries text.
const ENCODE: &str = r"
  const encode = (buffer) => {
    const bytes = new Uint8Array(buffer);
    let binary = '';
    // Chunked: `apply` on a several-megabyte array overflows the call stack.
    for (let i = 0; i < bytes.length; i += 0x8000) {
      binary += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(binary);
  };
";

/// Pre-ticks "Remember me" on the login form, and changes nothing else.
///
/// Why tick it: after sign-in the window stops being something the user
/// watches, and a collection can run for a while. With the remember-me cookie
/// in the jar the WebView silently re-authenticates when the short-lived
/// session cookie expires, instead of the run dying halfway through.
///
/// Why the box is left visible and still works: an earlier version hid it, on
/// the grounds that the wizard had already made the choice. That left the
/// caption behind — a stray sentence with nothing to tick — and hiding it too
/// meant guessing at a third-party page's markup, which breaks the moment
/// Geneanet reshuffles a class name. Silently *overriding* the box instead
/// would be worse again: a control that does nothing is a lie, and someone
/// unticking this on a shared machine means it.
///
/// Ticked, the window's profile keeps the sign-in between two runs of
/// OxidGene, as the user expects of a browser. A user who
/// unticks it simply gets the shorter session, and the probe that watches for
/// a re-login already handles the expiry.
///
/// The script runs at document start, before the form exists, so it watches
/// for the checkbox rather than assuming it is there.
pub const REMEMBER_ME: &str = r#"
(() => {
  const fix = () => {
    const box = document.querySelector('input[name="_remember_me"]');
    if (!box) return false;
    // Ticked, not hidden and not forced: the user can still change it, and
    // the form behaves exactly as Geneanet built it.
    box.checked = true;
    return true;
  };
  if (!fix()) {
    const observer = new MutationObserver(() => { if (fix()) observer.disconnect(); });
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }
})();
"#;

/// Covers the Geneanet page with OxidGene's own status panel.
///
/// The window is not hidden once the user has signed in, and not left showing
/// Geneanet either. Hiding it breaks cancellation outright — a hidden window
/// can never emit a close request, so a stalled collection becomes
/// unrecoverable — and leaving the site visible tells the user nothing about
/// what the app is doing or whether they may touch it.
///
/// Deliberately carries **no numbers**. The wizard's modal owns the progress
/// bars; two counters for one operation can only disagree. This says what is
/// happening in words and that closing the window cancels.
///
/// An overlay rather than a navigation: the collection runs on this page's
/// origin, and navigating away would take its session cookie out of scope for
/// the `fetch` calls that follow.
pub fn status_overlay(heading: &str, message: &str, hint: &str) -> String {
    // Everything user-visible is JSON-encoded rather than interpolated raw:
    // these strings come from the UI's translations, and a quote in one of
    // them would otherwise end the statement it sits in.
    let heading = json_string(heading);
    let message = json_string(message);
    let hint = json_string(hint);

    format!(
        r#"
(() => {{
  const ID = 'oxidgene-status';
  let panel = document.getElementById(ID);
  if (!panel) {{
    panel = document.createElement('div');
    panel.id = ID;
    panel.setAttribute('role', 'status');
    panel.style.cssText = [
      'position:fixed', 'inset:0', 'z-index:2147483647',
      'display:flex', 'flex-direction:column',
      'align-items:center', 'justify-content:center', 'gap:14px',
      'background:#0a0b0d', 'color:#e8dfc8',
      'font:400 15px/1.5 system-ui,-apple-system,Segoe UI,sans-serif',
      'text-align:center', 'padding:28px'
    ].join(';');
    panel.innerHTML =
      '<div id="' + ID + '-h" style="font-size:17px;font-weight:600"></div>' +
      '<div id="' + ID + '-m"></div>' +
      '<div id="' + ID + '-s" style="width:180px;height:6px;border-radius:999px;' +
        'background:#252d3d;overflow:hidden">' +
        '<div style="width:35%;height:100%;background:#e07820;' +
          'animation:oxg 1.3s ease-in-out infinite"></div></div>' +
      '<div id="' + ID + '-t" style="font-size:13px;color:#8a8172"></div>' +
      '<style>@keyframes oxg{{0%{{margin-left:-35%}}100%{{margin-left:100%}}}}</style>';
    document.documentElement.appendChild(panel);
  }}
  document.getElementById(ID + '-h').textContent = {heading};
  document.getElementById(ID + '-m').textContent = {message};
  document.getElementById(ID + '-t').textContent = {hint};
}})();
"#
    )
}

/// A string as a JSON (and JavaScript) literal, so a translated string can be
/// embedded in a script without a quote in it ending the statement.
fn json_string(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

/// Runs as every page of the synchronisation's window starts: a new page
/// has lost the status panel ([`status_overlay`]), which is drawn again
/// before the page shows. Silent in a frame.
pub const STARTED: &str = r"
if (window.top === window) {
  window.ipc.postMessage(JSON.stringify({ kind: 'started' }));
}
";

/// Runs on every page the login WebView loads, and says whether the session is
/// established yet.
///
/// Asking the API rather than reading the page is what makes this survive a
/// Geneanet redesign: the wizard needs to know that *the media API* answers,
/// which is the only thing the next step depends on. A login page, a captcha
/// and a Cloudflare interstitial are all simply "not yet".
pub const PROBE: &str = r"
(async () => {
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
  try {
    const r = await fetch('/media/api/deposits?page=1&per_page=1',
                          { headers: { 'X-Requested-With': 'XMLHttpRequest' } });
    if (r.ok) {
      const total = parseInt(r.headers.get('x-gnt-media-total') || '0', 10);
      send({ kind: 'auth', signed_in: true, deposits: total });
    } else {
      send({ kind: 'auth', signed_in: false, status: r.status });
    }
  } catch (e) {
    send({ kind: 'auth', signed_in: false, status: 0 });
  }
})();
";

/// Runs on every page the synchronisation's window loads, and reports, on a
/// page of `gw.geneanet.org`, what the page says of the signed-in user's
/// tree: `{kind: 'tree', base, sosa_reference}`, either `null` when the page
/// does not say (docs/geneanet-sync.md §5, step 2).
///
/// The base name is the GeneWeb base the history and the saisie API take:
/// read from the page's configuration (`basename`), else from the address
/// of a tree page (`/<base>?…`, `/<base>_w?…`). The Sosa reference is the
/// configuration's `indexZ` (docs/geneanet-upload-api.md §14). Both are read
/// from the page as it is served, no request is made; on another host the
/// script says nothing. The page is read once loaded, its configuration
/// being an inline script.
pub const TREE_PROBE: &str = r#"
(() => {
  if (location.hostname !== 'gw.geneanet.org') return;
  const read = () => {
    const send = (m) => window.ipc.postMessage(JSON.stringify(m));
    const html = document.documentElement ? document.documentElement.innerHTML : '';
    const found = (pattern) => { const m = html.match(pattern); return m ? m[1] : null; };
    let base = found(/["']?basename["']?\s*[:=]\s*["']([A-Za-z0-9_.-]+)["']/);
    if (!base) {
      const segment = (location.pathname.split('/')[1] || '').replace(/_w$/, '');
      const generic = ['', 'my-tree', 'setup', 'public', 'api', 'static'];
      if (/^[A-Za-z0-9_.-]+$/.test(segment) && !generic.includes(segment)) base = segment;
    }
    const reference = found(/["']?index[zZ]["']?\s*[:=]\s*["']?(\d+)/);
    send({ kind: 'tree', base, sosa_reference: reference === null ? null : parseInt(reference, 10) });
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', read, { once: true });
  } else {
    read();
  }
})();
"#;

/// What [`TREE_PROBE`] reports.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct TreePage {
    /// The GeneWeb base name, when the page names it.
    #[serde(default)]
    pub base: Option<String>,
    /// The base's Sosa reference (`indexZ`), when the page gives it.
    #[serde(default)]
    pub sosa_reference: Option<i32>,
}

/// The collection, reporting progress and its result over the WebView's IPC
/// channel instead of downloading a file.
///
/// This is the desktop wizard's login step, and the two stages it reports are the
/// two bars the spec draws.
///
/// With `resume`, it goes on from what an earlier run read on this page, and
/// takes the word from that run, which may still be waiting for an answer.
pub fn ipc_collection(resume: bool) -> String {
    format!(
        r"
(async () => {{
  const run = window.__oxidgeneRun = (window.__oxidgeneRun || 0) + 1;
  if (!{resume}) window.__oxidgeneReads = null;
  const send = (m) => {{
    if (window.__oxidgeneRun === run) window.ipc.postMessage(JSON.stringify(m));
  }};
{HELPERS}{LOCATE}{DETAILS}
  try {{
    send({{ kind: 'progress', stage: 'deposits', done: 0, total: 0 }});
    const deposits = await pages('/media/api/deposits',
      (n) => send({{ kind: 'progress', stage: 'deposits', done: n, total: 0 }}));

    const references = await pages('/media/api/references',
      (n) => send({{ kind: 'progress', stage: 'references', done: n, total: 0 }}));

    const details = await collectDetails(references,
      (done, total) => send({{ kind: 'progress', stage: 'details', done, total }}));

    const view_references = await locate(deposits, references,
      (done, total) => send({{ kind: 'progress', stage: 'locate', done, total }}));

    send({{ kind: 'collected',
           data: JSON.stringify({{ deposits, references, details, view_references }}) }});
  }} catch (e) {{
    send({{ kind: 'error', message: String(e && e.message ? e.message : e) }});
  }}
}})();
"
    )
}

/// Why a collection failed, as a log may say it: the numbers of the address,
/// which name the user's deposits, are left out.
pub fn failure_for_log(message: &str) -> String {
    let (path, reason) = message.split_once(" -> ").unwrap_or(("", message));
    let mut shown = String::new();
    for c in path.chars() {
        match c {
            c if !c.is_ascii_digit() => shown.push(c),
            _ if !shown.ends_with('#') => shown.push('#'),
            _ => {}
        }
    }
    let reason: String = reason.chars().take(80).collect();
    format!("{shown} -> {reason}")
}

/// Fetches media bytes and hands them back over IPC, one at a time.
///
/// This exists because **no direct download works**: every request from an
/// HTTP client is challenged by Cloudflare, whatever the cookie and whatever
/// the stack, so the bytes have to come through the browser that is already
/// authenticated. That is not a workaround for the check — a real browser on
/// the user's own session is the thing it is asking for.
///
/// One message per file rather than one at the end, so a run of several
/// hundred never assembles a single enormous IPC payload. `data` is base64
/// because IPC carries text.
///
/// # Same-origin
///
/// Renditions live on `gw.geneanet.org` while the collection runs on
/// `www.geneanet.org`, and a cross-origin `fetch` would be refused. The window
/// is therefore navigated to the host it is about to read from before this is
/// evaluated — the session cookie is set on `.geneanet.org`, so it covers both.
pub fn ipc_fetch(urls: &[String]) -> String {
    // Serialised here, so the script always receives a JSON array of strings.
    let urls_json = serde_json::to_string(urls).unwrap_or_else(|_| "[]".into());
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
  const urls = {urls_json};

{ENCODE}
  for (let i = 0; i < urls.length; i += 1) {{
    const url = urls[i];
    try {{
      const r = await fetch(url, {{ headers: {{ 'X-Requested-With': 'XMLHttpRequest' }} }});
      if (!r.ok) {{
        send({{ kind: 'fetched', url, error: 'HTTP ' + r.status }});
      }} else {{
        send({{ kind: 'fetched', url, data: encode(await r.arrayBuffer()) }});
      }}
    }} catch (e) {{
      send({{ kind: 'fetched', url, error: String(e && e.message ? e.message : e) }});
    }}
    send({{ kind: 'fetching', done: i + 1, total: urls.length }});
  }}

  send({{ kind: 'fetch_done' }});
}})();
"
    )
}

/// Asks Geneanet each single-page deposit's exact byte length.
///
/// This is stage 2 of the login step, and the whole of the archive matching: a `HEAD`
/// returns a `Content-Length` and no body, so several hundred of them transfer
/// nothing while telling us exactly which local file is which. `deposit_ids`
/// is JSON — only single-page deposits belong in it, because a multi-page
/// deposit downloads as a ZIP Geneanet streams without a length at all.
///
/// Runs in the login window for the same reason the collection does: these are
/// requests to geneanet.org, and they come from the browser that holds the
/// session.
pub fn ipc_sizes(deposit_ids: &[i64]) -> String {
    let deposit_ids_json = serde_json::to_string(deposit_ids).unwrap_or_else(|_| "[]".into());
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
  const ids = {deposit_ids_json};
  const sizes = {{}};
  try {{
    for (let i = 0; i < ids.length; i++) {{
      const r = await fetch('/media/download/?deposits[]=' + ids[i],
                            {{ method: 'HEAD',
                              headers: {{ 'X-Requested-With': 'XMLHttpRequest' }} }});
      const length = r.headers.get('content-length');
      if (r.ok && length) sizes[ids[i]] = parseInt(length, 10);
      if (i % 10 === 0 || i === ids.length - 1) {{
        send({{ kind: 'sizing', done: i + 1, total: ids.length }});
      }}
    }}
    send({{ kind: 'sized', sizes }});
  }} catch (e) {{
    // A failed sizing pass is not a failed step: every photo it could not
    // measure is simply downloaded instead of matched.
    send({{ kind: 'sized', sizes }});
  }}
}})();
"
    )
}

/// The pace of the synchronisation's requests (docs/geneanet-sync.md §2):
/// one at a time, never two in flight, and at least one second between the
/// end of one and the start of the next.
///
/// The pacing lives in the page, not in the caller: the queue and the time
/// of the last request are kept on the window's `window` object, which
/// every script evaluated in it shares, so that no way of calling these
/// scripts — two evaluated at once, one right after another — can make two
/// requests closer than that. A navigation clears them, and takes longer
/// than a second.
const PACED: &str = r"
  const paced = (request) => {
    const state = window.__oxidgeneSync ||
      (window.__oxidgeneSync = { queue: Promise.resolve(), last: 0 });
    const run = state.queue.then(async () => {
      const wait = state.last + 1000 - Date.now();
      if (wait > 0) await new Promise((resolve) => setTimeout(resolve, wait));
      try {
        return await request();
      } finally {
        state.last = Date.now();
      }
    });
    state.queue = run.catch(() => {});
    return run;
  };
";

/// One call of the saisie API ([`crate::sync::request::Call`]), its
/// answer's bytes sent back base64-encoded: `{kind: 'saisie', id, status,
/// data}`, or `{kind: 'saisie', id, status, error}` for an HTTP error or a
/// network failure ([`SyncReply`]). `id` is the caller's, to tell the
/// answers apart.
///
/// Evaluated on a page of `gw.geneanet.org`, whose session cookie the
/// request carries (`credentials: 'same-origin'`).
pub fn ipc_saisie(id: u64, call: &crate::sync::request::Call) -> String {
    ipc_saisie_at(id, &call.url, &call.body)
}

/// [`ipc_saisie`] of a call already built: its path with its query, and its
/// form body. The service hands the window calls it built with
/// [`crate::sync::request::Base`], as these two strings.
pub fn ipc_saisie_at(id: u64, url: &str, body: &str) -> String {
    let url = json_string(url);
    let body = json_string(body);
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
{PACED}{ENCODE}
  try {{
    const answer = await paced(async () => {{
      const r = await fetch({url}, {{
        method: 'POST',
        credentials: 'same-origin',
        headers: {{
          'X-Requested-With': 'XMLHttpRequest',
          'Content-Type': 'application/x-www-form-urlencoded; charset=UTF-8'
        }},
        body: {body}
      }});
      return {{ ok: r.ok, status: r.status, bytes: await r.arrayBuffer() }};
    }});
    if (answer.ok) {{
      send({{ kind: 'saisie', id: {id}, status: answer.status, data: encode(answer.bytes) }});
    }} else {{
      send({{ kind: 'saisie', id: {id}, status: answer.status, error: 'HTTP ' + answer.status }});
    }}
  }} catch (e) {{
    send({{ kind: 'saisie', id: {id}, error: String(e && e.message ? e.message : e) }});
  }}
}})();
"
    )
}

/// How much of a refusal's body the window sends back, in characters.
const REFUSAL_MAX: usize = 4000;

/// One write of the media API (docs/geneanet-sync.md §10.3): `url` is its
/// path, `form` a [`crate::sync::media::MediaForm`] as JSON. The answer's
/// text is sent back, empty for a `204`: `{kind: 'media', id, status,
/// data}`, or `{…, error}` ([`SyncReply`]) with the start of what a refusal
/// says in `data`, paced as [`ipc_saisie`] is.
///
/// Evaluated on a page of `www.geneanet.org`. A path outside the media API
/// and a form that is no JSON object are refused without a request: `form`
/// is parsed, never evaluated.
pub fn ipc_media_at(id: u64, url: &str, form: &str) -> String {
    let allowed = url.starts_with(crate::sync::media::API) && !url.contains("..");
    let url = json_string(if allowed { url } else { "" });
    let form = json_string(form);
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
{PACED}
  try {{
    const url = {url};
    if (!url) throw new Error('not a media address');
    const form = JSON.parse({form});
    const answer = await paced(async () => {{
      let body;
      if (form.files.length) {{
        body = new FormData();
        for (const [name, value] of form.fields) body.append(name, value);
        for (const file of form.files) {{
          const bytes = Uint8Array.from(atob(file.data), (c) => c.charCodeAt(0));
          body.append(file.field, new Blob([bytes], {{ type: file.mime }}), file.name);
        }}
      }} else if (form.fields.length) {{
        body = new URLSearchParams(form.fields);
      }}
      const r = await fetch(url, {{
        method: form.method,
        credentials: 'same-origin',
        headers: {{ 'X-Requested-With': 'XMLHttpRequest' }},
        body
      }});
      return {{ ok: r.ok, status: r.status, text: await r.text() }};
    }});
    if (answer.ok) {{
      send({{ kind: 'media', id: {id}, status: answer.status, data: answer.text }});
    }} else {{
      send({{
        kind: 'media', id: {id}, status: answer.status,
        data: answer.text.slice(0, {REFUSAL_MAX}), error: 'HTTP ' + answer.status
      }});
    }}
  }} catch (e) {{
    send({{ kind: 'media', id: {id}, error: String(e && e.message ? e.message : e) }});
  }}
}})();
"
    )
}

/// One of Geneanet's two histories (docs/geneanet-sync.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryFeed {
    /// Persons and families: `/my-tree/api/history/editing`.
    Editing,
    /// Media: `/my-tree/api/history/media`.
    Media,
}

impl HistoryFeed {
    /// The feed's path on `gw.geneanet.org`.
    pub fn path(self) -> &'static str {
        match self {
            Self::Editing => "/my-tree/api/history/editing",
            Self::Media => "/my-tree/api/history/media",
        }
    }

    /// The address of one page of the feed: `limit` entries from `offset`,
    /// relative to `gw.geneanet.org`.
    pub fn page_url(self, base: &str, limit: u32, offset: u32) -> String {
        format!(
            "{}?basename={}&limit={limit}&offset={offset}",
            self.path(),
            crate::sync::request::percent_encode(base.as_bytes())
        )
    }
}

/// One page of a history, its JSON text sent back: `{kind: 'history', id,
/// status, data}`, or `{…, error}` ([`SyncReply`]), paced as [`ipc_saisie`]
/// is.
pub fn ipc_history(id: u64, feed: HistoryFeed, base: &str, limit: u32, offset: u32) -> String {
    ipc_history_at(id, &feed.page_url(base, limit, offset))
}

/// [`ipc_history`] of a page whose address is already built
/// ([`HistoryFeed::page_url`]).
pub fn ipc_history_at(id: u64, url: &str) -> String {
    let url = json_string(url);
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
{PACED}
  try {{
    const answer = await paced(async () => {{
      const r = await fetch({url}, {{
        credentials: 'same-origin',
        headers: {{ 'X-Requested-With': 'XMLHttpRequest' }}
      }});
      return {{ ok: r.ok, status: r.status, text: await r.text() }};
    }});
    if (answer.ok) {{
      send({{ kind: 'history', id: {id}, status: answer.status, data: answer.text }});
    }} else {{
      send({{ kind: 'history', id: {id}, status: answer.status, error: 'HTTP ' + answer.status }});
    }}
  }} catch (e) {{
    send({{ kind: 'history', id: {id}, error: String(e && e.message ? e.message : e) }});
  }}
}})();
"
    )
}

/// The path every request on the tree's operations is under.
const OPERATIONS: &str = "/my-tree/operations/";

/// One request on the tree's operations (docs/geneanet-sync.md §9.2): `path`
/// read, or sent `body`, a JSON text. The answer's bytes are sent back
/// base64-encoded: `{kind: 'operation', id, status, data}`, or `{…, error}`
/// ([`SyncReply`]).
///
/// Evaluated on a page of `gw.geneanet.org`. A path outside the operations
/// is refused without a request.
pub fn ipc_operation(id: u64, path: &str, body: Option<&str>) -> String {
    let allowed = path.starts_with(OPERATIONS) && !path.contains("..");
    let path = json_string(if allowed { path } else { "" });
    let body = body.map_or_else(|| "null".to_owned(), json_string);
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
{ENCODE}
  try {{
    const path = {path};
    const body = {body};
    if (!path) throw new Error('not an operation');
    const r = await fetch(path, {{
      method: body === null ? 'GET' : 'POST',
      credentials: 'same-origin',
      headers: body === null
        ? {{}}
        : {{ 'Accept': 'application/json', 'Content-Type': 'application/json' }},
      body: body === null ? undefined : body
    }});
    if (r.ok) {{
      send({{ kind: 'operation', id: {id}, status: r.status, data: encode(await r.arrayBuffer()) }});
    }} else {{
      send({{ kind: 'operation', id: {id}, status: r.status, error: 'HTTP ' + r.status }});
    }}
  }} catch (e) {{
    send({{ kind: 'operation', id: {id}, error: String(e && e.message ? e.message : e) }});
  }}
}})();
"
    )
}

/// Sends a `.gw` file with the page's own form, "Remplacer l'arbre"
/// (docs/geneanet-sync.md §9.2), the given names left as the file writes
/// them: Geneanet would otherwise rewrite their capitals. Says `{kind:
/// 'operation', id, status: 200, data}` once Geneanet took the file, and
/// `{…, error}` when the page has no such form or refused it: nothing is
/// then replaced.
///
/// Evaluated on the page where Geneanet replaces the tree, loaded.
pub fn ipc_replace_tree(id: u64, gw_base64: &str) -> String {
    let gw = json_string(gw_base64);
    format!(
        r"
(async () => {{
  const send = (m) => window.ipc.postMessage(JSON.stringify(m));
  const refuse = (why) => send({{ kind: 'operation', id: {id}, error: String(why) }});
  try {{
    // The page builds its form once its scripts have run.
    let page;
    let input;
    for (let tries = 0; tries < 40; tries++) {{
      const form = document.querySelector('#form-upload');
      const scope = form && window.angular && window.angular.element(form).scope();
      page = scope && scope.ctrl;
      input = document.querySelector('input[type=file]');
      if (page && page.uploadTree && page.dropzone && input) break;
      page = undefined;
      await new Promise((resolve) => setTimeout(resolve, 500));
    }}
    if (!page) {{
      refuse('no form');
      return;
    }}
    let sent = false;
    const submit = () => {{
      if (sent) return;
      sent = true;
      try {{
        const data = window.angular.copy(page.formData);
        data.mode = 'replace';
        data.lf = 'false';
        page.uploadTree(page.gntGenewebApiHelper.convertBooleanStringToBoolean(data)).then(
          () => send({{ kind: 'operation', id: {id}, status: 200, data: '' }}),
          (e) => refuse(e || 'refused')
        );
      }} catch (e) {{
        refuse(e && e.message ? e.message : e);
      }}
    }};
    page.dropzone.uploader.bind('FilesAdded', () => setTimeout(submit, 0));
    const bytes = Uint8Array.from(atob({gw}), (c) => c.charCodeAt(0));
    const files = new DataTransfer();
    files.items.add(new File([bytes], 'oxidgene.gw', {{ type: 'text/plain' }}));
    input.files = files.files;
    input.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }} catch (e) {{
    refuse(e && e.message ? e.message : e);
  }}
}})();
"
    )
}

/// What [`ipc_saisie`], [`ipc_history`], [`ipc_media_at`],
/// [`ipc_operation`] and [`ipc_replace_tree`] send back over IPC.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SyncReply {
    /// A saisie call's answer.
    Saisie(SyncAnswer),
    /// A history page.
    History(SyncAnswer),
    /// A write of the media API.
    Media(SyncAnswer),
    /// A request on the tree's operations.
    Operation(SyncAnswer),
}

/// An answer of the window: the caller's id, the HTTP status when there
/// was one, and the data or the error.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct SyncAnswer {
    /// The caller's id.
    pub id: u64,
    /// The HTTP status, absent after a network failure.
    #[serde(default)]
    pub status: Option<u16>,
    /// A saisie answer's bytes in base64, a history page's JSON.
    #[serde(default)]
    pub data: Option<String>,
    /// What went wrong.
    #[serde(default)]
    pub error: Option<String>,
}

impl SyncAnswer {
    /// A saisie answer's bytes.
    ///
    /// # Errors
    ///
    /// The window's error, or base64 that does not decode.
    pub fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        use base64::Engine as _;
        Ok(base64::engine::general_purpose::STANDARD.decode(self.data()?)?)
    }

    /// A history page's JSON.
    ///
    /// # Errors
    ///
    /// The window's error, or an answer without data.
    pub fn data(&self) -> anyhow::Result<&str> {
        match (&self.data, &self.error) {
            (Some(data), None) => Ok(data),
            (_, Some(error)) => anyhow::bail!("Geneanet answered: {error}"),
            (None, None) => anyhow::bail!("Geneanet's answer carried nothing"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_collection_is_logged_without_the_deposits_numbers() {
        assert_eq!(
            failure_for_log("/media/api/deposits/123/views/45/references -> HTTP 503"),
            "/media/api/deposits/#/views/#/references -> HTTP 503"
        );
        assert_eq!(failure_for_log("x is undefined"), " -> x is undefined");
    }

    #[test]
    fn an_operation_stays_under_the_tree_s_operations() {
        let read = ipc_operation(7, "/my-tree/operations/update", None);
        assert!(read.contains(r#"const path = "/my-tree/operations/update";"#));
        assert!(read.contains("const body = null;"));
        for outside in ["/my-tree/settings/", "/my-tree/operations/../settings/"] {
            assert!(ipc_operation(7, outside, None).contains(r#"const path = "";"#));
        }
        let sent = ipc_operation(8, "/my-tree/operations/api/export", Some(r#"{"a":"b"}"#));
        assert!(sent.contains(r#"const body = "{\"a\":\"b\"}";"#));
    }

    #[test]
    fn the_replacement_keeps_the_capitals_of_the_given_names() {
        let script = ipc_replace_tree(9, "Z3c=");
        assert!(script.contains("data.lf = 'false';"));
        assert!(script.contains("data.mode = 'replace';"));
        assert!(script.contains(r#"atob("Z3c=")"#));
    }

    #[test]
    fn the_remember_me_box_is_ticked_but_left_alone_otherwise() {
        // It stays visible, stays usable, and is not re-ticked behind the
        // user's back. A control that ignores the person operating it is a
        // lie, and this one guards a months-long credential.
        assert!(REMEMBER_ME.contains("box.checked = true"));
        assert!(
            !REMEMBER_ME.contains("style.display"),
            "the box and its caption must not be hidden"
        );
        assert!(
            !REMEMBER_ME.contains("addEventListener('submit'"),
            "the box must not be overridden at submit time"
        );
    }

    #[test]
    fn a_quote_in_a_translation_cannot_break_out_of_the_overlay_script() {
        // The overlay's strings come from the UI's translation tables, which
        // hold apostrophes and quotation marks in both languages. Interpolated
        // raw, one of them would end the statement it sits in and the panel
        // would silently fail to appear.
        let script = status_overlay(
            r#"He said "hello""#,
            "L\u{2019}import est en cours",
            "Backslash \\ and newline \n",
        );

        assert!(script.contains(r#"\"hello\""#), "quotes must be escaped");
        assert!(!script.contains("\n\"") || script.contains("\\n"));
        // The panel is still assembled: escaping must not mangle the script.
        assert!(script.contains("oxidgene-status"));
    }

    #[test]
    fn the_overlay_carries_no_progress_numbers() {
        // The wizard's modal owns the counters. Two counters for one operation
        // can only disagree, and the window is the one that cannot be kept in
        // step with the import.
        let script = status_overlay("Working", "Reading your photo list", "Close to cancel");

        for numeric in ["done", "total", "%", "/ "] {
            assert!(
                !script.contains(&format!("textContent = {numeric}")),
                "the overlay must not render {numeric}"
            );
        }
    }

    #[test]
    fn the_overlay_updates_in_place_rather_than_stacking() {
        // It is evaluated again on every stage change, so it must find the
        // panel it already made instead of appending a second one.
        let script = status_overlay("a", "b", "c");
        assert!(script.contains("getElementById(ID)"));
        assert!(script.contains("if (!panel)"));
    }

    #[test]
    fn the_fetch_script_streams_one_file_at_a_time() {
        // A run can cover several hundred files. Collecting them into one IPC
        // message would build an enormous string in the page before anything
        // crossed the boundary.
        let script = ipc_fetch(&["/a.jpg".to_owned(), "/b.jpg".to_owned()]);

        assert!(script.contains("kind: 'fetched'"));
        assert!(script.contains("kind: 'fetch_done'"));
        assert!(script.contains("for (let i = 0"), "must loop, not batch");
    }

    #[test]
    fn the_fetch_script_chunks_its_base64() {
        // `String.fromCharCode.apply` over a multi-megabyte array overflows
        // the call stack — a scan is exactly that size.
        assert!(ipc_fetch(&[]).contains("i += 0x8000"));
    }

    #[test]
    fn a_failed_fetch_is_reported_per_file_not_thrown() {
        // One unreachable medium must not abandon the several hundred after
        // it; the import reports it as skipped and carries on.
        let script = ipc_fetch(&[]);
        assert!(script.contains("error: 'HTTP ' + r.status"));
        assert!(script.contains("catch (e)"));
    }

    #[test]
    fn the_sizing_pass_asks_for_no_body() {
        // The whole point: several hundred requests that transfer nothing. A
        // GET here would pull the entire account down to learn its lengths.
        let script = ipc_sizes(&[1, 2, 3]);
        assert!(script.contains("const ids = [1,2,3];"));
        assert!(script.contains("method: 'HEAD'"));
        assert!(script.contains("content-length"));
        // The trailing slash is not decoration — without it Geneanet answers
        // 301 to the same path with one, doubling the request count.
        assert!(script.contains("/media/download/?deposits[]="));
    }

    #[test]
    fn the_scripts_only_read() {
        // A user is going to run these against their own account. Nothing in
        // them should mutate anything, so no write verbs.
        for script in [
            ipc_collection(false),
            ipc_sizes(&[]),
            ipc_fetch(&[]),
            PROBE.to_string(),
        ] {
            for verb in [
                "method: 'POST'",
                "method:'POST'",
                "method: 'DELETE'",
                "'PUT'",
            ] {
                assert!(
                    !script.contains(verb),
                    "the collection scripts must not {verb}"
                );
            }
        }
    }

    #[test]
    fn every_script_sends_the_header_the_api_demands() {
        // Without this every call 403s, which would look like an auth problem.
        for script in [
            ipc_collection(false),
            ipc_sizes(&[]),
            ipc_fetch(&[]),
            PROBE.to_string(),
        ] {
            assert!(script.contains("X-Requested-With"));
        }
    }

    #[test]
    fn the_ipc_script_reports_the_shape_the_manifest_builder_parses() {
        // The three keys `BrowserCollection` deserialises. Renaming one here
        // without renaming it there would only fail at runtime, on a live
        // account, after a login — so it is pinned.
        let script = ipc_collection(false);
        for key in ["deposits", "references", "details", "view_references"] {
            assert!(script.contains(key), "the IPC collection must send {key}");
        }
        assert!(script.contains("collectDetails"));
        assert!(script.contains("Math.min(4, ids.length)"));
        assert!(script.contains("window.ipc.postMessage"));
    }

    #[test]
    fn the_tree_probe_reads_the_page_and_sends_no_request() {
        // It runs on every page of the window: it must cost Geneanet nothing.
        assert!(!TREE_PROBE.contains("fetch("));
        assert!(TREE_PROBE.contains("gw.geneanet.org"));
        assert!(TREE_PROBE.contains("kind: 'tree'"));
        let page: TreePage =
            serde_json::from_str(r#"{"kind":"tree","base":"base_a","sosa_reference":12}"#)
                .expect("parses");
        assert_eq!(page.base.as_deref(), Some("base_a"));
        assert_eq!(page.sosa_reference, Some(12));
        let unknown: TreePage =
            serde_json::from_str(r#"{"kind":"tree","base":null,"sosa_reference":null}"#)
                .expect("parses");
        assert_eq!(unknown.base, None);
    }

    #[test]
    fn a_built_call_and_its_parts_give_the_same_script() {
        let base = crate::sync::request::Base {
            name: "base_a".to_owned(),
            lang: "en".to_owned(),
            sosa_reference: None,
        };
        let call = base.read_person(7);
        assert_eq!(
            ipc_saisie(3, &call),
            ipc_saisie_at(3, &call.url, &call.body)
        );
        assert_eq!(
            ipc_history(4, HistoryFeed::Editing, "base_a", 25, 0),
            ipc_history_at(4, &HistoryFeed::Editing.page_url("base_a", 25, 0))
        );
    }

    #[test]
    fn the_ipc_script_never_downloads_a_file() {
        // The console script's blob-and-click ending has no place in a WebView
        // the user never sees a downloads bar for.
        let script = ipc_collection(false);
        assert!(!script.contains("createObjectURL"));
        assert!(!script.contains("a.click()"));
    }
}
