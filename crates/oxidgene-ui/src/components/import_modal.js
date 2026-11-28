// What the import dialog asks of the browser in the web build: sending the
// file the reader picked, itself, with its progress reported as it goes
// (components/import_modal.rs). Every call is handed `send`, which carries
// a message back to Rust, and `config`, its values; the session's CSRF token
// is set here rather than by the API client (docs/authentication.md §4.4).
//
// The messages, as `{ kind }`: `upload` (`done`, `total`) while the bytes
// go, `started` (`job_id`) once the server took the import, `error` when
// anything failed; and, while a session file is read, `cancelled`, `reading`,
// `read` (`name`, `session`) and `failed` (`status`, `body`).
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneImport ??= (() => {
    const ACCEPTED = 202;
    const FILE_INPUT_ID = "oxidgene-file-import-input";

    const open = address => {
        const xhr = new XMLHttpRequest();
        xhr.open("POST", address);
        return xhr;
    };

    const protect = (xhr, csrf) => {
        if (csrf) xhr.setRequestHeader("X-OxidGene-CSRF", csrf);
    };

    // Reports the progress of the bytes sent, the server's acceptance of the
    // import with its job, and a failure.
    const follow = (send, xhr, unknownTotal) => {
        xhr.upload.onprogress = event => send({
            kind: "upload",
            done: event.loaded,
            total: event.lengthComputable ? event.total : unknownTotal,
        });
        xhr.onerror = () => send({ kind: "error" });
        xhr.onload = () => {
            let job = null;
            try {
                job = xhr.status === ACCEPTED ? JSON.parse(xhr.responseText)?.job_id : null;
            } catch {}
            send(job ? { kind: "started", job_id: job } : { kind: "error" });
        };
    };

    return {
        // Sends the file chosen in the dialog's input, whole, as the body of
        // an upload in `format`; a GeneWeb file also names itself.
        uploadFile(send, { endpoint, format, csrf }) {
            const file = document.getElementById(FILE_INPUT_ID)?.files?.[0];
            if (!file) {
                send({ kind: "error" });
                return;
            }
            const params = new URLSearchParams({ format });
            if (format === "geneweb") params.set("filename", file.name);
            const xhr = open(endpoint + "?" + params.toString());
            xhr.setRequestHeader("Content-Type", "application/octet-stream");
            protect(xhr, csrf);
            follow(send, xhr, file.size);
            xhr.send(file);
        },

        // Sends the Geneanet export (`gw`, base64) and the session file the
        // page kept since the login step, as one multipart form.
        uploadSession(send, { endpoint, gw, name, fidelity, csrf }) {
            const session = globalThis.oxidgeneGeneanetSession;
            if (!session) {
                send({ kind: "error" });
                return;
            }
            const bytes = Uint8Array.from(atob(gw), character => character.charCodeAt(0));
            const form = new FormData();
            form.append("gw", new Blob([bytes]), name);
            form.append("media_fidelity", fidelity);
            form.append("session", session, session.name);
            const xhr = open(endpoint);
            protect(xhr, csrf);
            follow(send, xhr, 0);
            xhr.send(form);
        },

        // Lets the reader pick a saved session and has the server read it,
        // keeping nothing: the page holds on to the file, which the import
        // sends again.
        pickSession(send, { endpoint, csrf }) {
            const input = document.createElement("input");
            input.type = "file";
            input.accept = ".zip,.json,application/zip,application/json";
            input.addEventListener("cancel", () => send({ kind: "cancelled" }));
            input.addEventListener("change", () => {
                const file = input.files?.[0];
                if (!file) {
                    send({ kind: "cancelled" });
                    return;
                }
                send({ kind: "reading" });
                const xhr = open(endpoint);
                xhr.setRequestHeader("Content-Type", "application/octet-stream");
                protect(xhr, csrf);
                xhr.onerror = () => send({ kind: "failed", status: 0, body: "" });
                xhr.onload = () => {
                    if (xhr.status !== 200) {
                        send({ kind: "failed", status: xhr.status, body: xhr.responseText });
                        return;
                    }
                    // Kept for the import, which sends the same file again.
                    globalThis.oxidgeneGeneanetSession = file;
                    send({ kind: "read", name: file.name, session: JSON.parse(xhr.responseText) });
                };
                xhr.send(file);
            });
            input.click();
        },

        // Lets go of the session file the page held on to.
        forgetSession() {
            delete globalThis.oxidgeneGeneanetSession;
        },
    };
})();
