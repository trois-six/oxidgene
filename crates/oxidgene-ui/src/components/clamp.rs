//! Scroll offsets kept inside what is left to scroll (`clamp.js`).

use serde_json::json;

use crate::browser::Module;

const CLAMP: Module = Module::new("oxidgeneClamp", include_str!("clamp.js"));

/// Keeps a resized textarea's scroll offset within its content, from the
/// moment it takes the focus. Installed once per page.
pub(crate) fn textareas() {
    let _ = CLAMP.call("textareas", &[]);
}

/// Keeps the scroll offset of the box matching `selector` within its
/// content, on every patch of it.
pub(crate) fn content(selector: &str) {
    let _ = CLAMP.call("content", &[json!(selector)]);
}

/// Scrolls the box matching `selector` to its top, now and next frame.
pub(crate) fn top(selector: &str) {
    let _ = CLAMP.call("top", &[json!(selector)]);
}
