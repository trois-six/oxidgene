import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/components/import_modal.js", import.meta.url), "utf8");
const run = new Function(
    "window", "globalThis", "document", "XMLHttpRequest", "FormData", "Blob", "URLSearchParams", "atob", source,
);

class FormData {
    constructor() { this.entries = []; }
    append(...entry) { this.entries.push(entry); }
}

class Blob {
    constructor(parts) { this.parts = parts; }
}

function setup() {
    const window = {};
    const page = {};
    const requests = [];
    class XMLHttpRequest {
        constructor() { this.headers = {}; this.upload = {}; requests.push(this); }
        open(method, address) { this.method = method; this.address = address; }
        setRequestHeader(name, value) { this.headers[name] = value; }
        send(body) { this.body = body; }
    }
    const document = { elements: {}, created: [] };
    document.getElementById = id => document.elements[id] ?? null;
    document.createElement = () => {
        const listeners = {};
        const input = {
            listeners, clicks: 0, files: [],
            addEventListener: (type, listener) => { listeners[type] = listener; },
            click() { this.clicks += 1; },
        };
        document.created.push(input);
        return input;
    };
    run(window, page, document, XMLHttpRequest, FormData, Blob, URLSearchParams,
        text => Buffer.from(text, "base64").toString("binary"));
    const sent = [];
    return { module: window.oxidgeneImport, page, requests, sent, send: message => sent.push(message), document };
}

const finish = (request, status, responseText) => {
    request.status = status;
    request.responseText = responseText;
    request.onload();
};

test("the chosen file is posted whole with its format, and CSRF token", () => {
    const f = setup();
    const file = { name: "tree_a.ged", size: 12 };
    f.document.elements["oxidgene-file-import-input"] = { files: [file] };
    f.module.uploadFile(f.send, { endpoint: "/api/import", format: "gedcom", csrf: "token" });
    const [request] = f.requests;
    assert.equal(request.method, "POST");
    assert.equal(request.address, "/api/import?format=gedcom");
    assert.equal(request.headers["Content-Type"], "application/octet-stream");
    assert.equal(request.headers["X-OxidGene-CSRF"], "token");
    assert.equal(request.body, file);
});

test("a GeneWeb file also names itself, and no token means no header", () => {
    const f = setup();
    f.document.elements["oxidgene-file-import-input"] = { files: [{ name: "tree_a.gw", size: 3 }] };
    f.module.uploadFile(f.send, { endpoint: "/api/import", format: "geneweb", csrf: null });
    assert.equal(f.requests[0].address, "/api/import?format=geneweb&filename=tree_a.gw");
    assert.equal("X-OxidGene-CSRF" in f.requests[0].headers, false);
});

test("no file in the input is an error and posts nothing", () => {
    const f = setup();
    f.module.uploadFile(f.send, { endpoint: "/e", format: "gedcom", csrf: null });
    f.document.elements["oxidgene-file-import-input"] = { files: [] };
    f.module.uploadFile(f.send, { endpoint: "/e", format: "gedcom", csrf: null });
    assert.deepEqual(f.sent, [{ kind: "error" }, { kind: "error" }]);
    assert.equal(f.requests.length, 0);
});

test("the upload reports its progress, the file's size standing for an unknown total", () => {
    const f = setup();
    f.document.elements["oxidgene-file-import-input"] = { files: [{ name: "a.ged", size: 50 }] };
    f.module.uploadFile(f.send, { endpoint: "/e", format: "gedcom", csrf: null });
    const [request] = f.requests;
    request.upload.onprogress({ loaded: 10, lengthComputable: true, total: 40 });
    request.upload.onprogress({ loaded: 20, lengthComputable: false, total: 0 });
    assert.deepEqual(f.sent, [
        { kind: "upload", done: 10, total: 40 },
        { kind: "upload", done: 20, total: 50 },
    ]);
});

test("an accepted import reports its job, anything else is an error", () => {
    const f = setup();
    f.document.elements["oxidgene-file-import-input"] = { files: [{ name: "a.ged", size: 1 }] };
    for (const [status, body] of [[202, '{"job_id":"job-1"}'], [202, "{}"], [202, "not json"], [500, '{"job_id":"x"}']]) {
        f.module.uploadFile(f.send, { endpoint: "/e", format: "gedcom", csrf: null });
        finish(f.requests.at(-1), status, body);
    }
    f.module.uploadFile(f.send, { endpoint: "/e", format: "gedcom", csrf: null });
    f.requests.at(-1).onerror();
    assert.deepEqual(f.sent, [
        { kind: "started", job_id: "job-1" },
        { kind: "error" }, { kind: "error" }, { kind: "error" }, { kind: "error" },
    ]);
});

test("a Geneanet import sends the export and the kept session as one form", () => {
    const f = setup();
    const session = { name: "session_a.zip" };
    f.page.oxidgeneGeneanetSession = session;
    f.module.uploadSession(f.send, {
        endpoint: "/api/session-import", gw: Buffer.from("gw text").toString("base64"),
        name: "tree_a.gw", fidelity: "originals", csrf: "token",
    });
    const [request] = f.requests;
    assert.equal(request.address, "/api/session-import");
    assert.equal(request.headers["X-OxidGene-CSRF"], "token");
    const [gw, fidelity, kept] = request.body.entries;
    assert.equal(gw[0], "gw");
    assert.equal(Buffer.from(gw[1].parts[0]).toString(), "gw text");
    assert.equal(gw[2], "tree_a.gw");
    assert.deepEqual(fidelity, ["media_fidelity", "originals"]);
    assert.deepEqual(kept, ["session", session, "session_a.zip"]);
    request.upload.onprogress({ loaded: 5, lengthComputable: false });
    finish(request, 202, '{"job_id":"job-2"}');
    assert.deepEqual(f.sent, [{ kind: "upload", done: 5, total: 0 }, { kind: "started", job_id: "job-2" }]);
});

test("without the kept session file the import cannot start", () => {
    const f = setup();
    f.module.uploadSession(f.send, { endpoint: "/e", gw: "", name: "n", fidelity: "x", csrf: null });
    assert.deepEqual(f.sent, [{ kind: "error" }]);
    assert.equal(f.requests.length, 0);
});

test("picking a session opens a file input restricted to what a session can be", () => {
    const f = setup();
    f.module.pickSession(f.send, { endpoint: "/read", csrf: null });
    const [input] = f.document.created;
    assert.equal(input.type, "file");
    assert.equal(input.accept, ".zip,.json,application/zip,application/json");
    assert.equal(input.clicks, 1);
});

test("cancelling the picker, or choosing nothing, reports a cancellation", () => {
    const f = setup();
    f.module.pickSession(f.send, { endpoint: "/read", csrf: null });
    const [input] = f.document.created;
    input.listeners.cancel();
    input.files = [];
    input.listeners.change();
    assert.deepEqual(f.sent, [{ kind: "cancelled" }, { kind: "cancelled" }]);
    assert.equal(f.requests.length, 0);
});

test("a picked session is read by the server and kept by the page for the import", () => {
    const f = setup();
    f.module.pickSession(f.send, { endpoint: "/read", csrf: "token" });
    const [input] = f.document.created;
    const file = { name: "session_a.json" };
    input.files = [file];
    input.listeners.change();
    const [request] = f.requests;
    assert.equal(request.headers["Content-Type"], "application/octet-stream");
    assert.equal(request.headers["X-OxidGene-CSRF"], "token");
    assert.equal(request.body, file);
    finish(request, 200, '{"deposits":2}');
    assert.deepEqual(f.sent, [
        { kind: "reading" },
        { kind: "read", name: "session_a.json", session: { deposits: 2 } },
    ]);
    assert.equal(f.page.oxidgeneGeneanetSession, file);
    f.module.forgetSession();
    assert.equal("oxidgeneGeneanetSession" in f.page, false);
});

test("a session the server refuses is reported with its status and body, and not kept", () => {
    const f = setup();
    f.module.pickSession(f.send, { endpoint: "/read", csrf: null });
    const [input] = f.document.created;
    input.files = [{ name: "bad.zip" }];
    input.listeners.change();
    finish(f.requests[0], 422, "not a session");
    f.requests[0].onerror();
    assert.deepEqual(f.sent.slice(1), [
        { kind: "failed", status: 422, body: "not a session" },
        { kind: "failed", status: 0, body: "" },
    ]);
    assert.equal("oxidgeneGeneanetSession" in f.page, false);
});
