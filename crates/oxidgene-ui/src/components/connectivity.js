// The network coming and going, reported to Rust as `true` (online) and
// `false` (offline) for as long as the task reading it lives. Run as the
// body of an async function.
window.addEventListener("online", () => dioxus.send(true));
window.addEventListener("offline", () => dioxus.send(false));
