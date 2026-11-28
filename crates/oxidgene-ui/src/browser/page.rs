//! What the interface asks of the page it runs in (`page.js`): the focus,
//! the scroll, a measure, a wait for a frame.

use serde_json::{Value, json};

use super::Module;

const PAGE: Module = Module::new("oxidgenePage", include_str!("page.js"));

/// Moves the focus to the first element matching `selector`.
pub fn focus(selector: &str) {
    let _ = PAGE.call("focus", &[json!(selector)]);
}

/// Moves the focus to the element `id`, if the page has it.
pub fn focus_id(id: &str) {
    let _ = PAGE.call("focusId", &[json!(id)]);
}

/// Clicks the first element matching `selector`, for a shortcut that opens a
/// menu by the same route as a click on its trigger.
pub fn click(selector: &str) {
    let _ = PAGE.call("click", &[json!(selector)]);
}

/// Enter advances to the next field instead of doing nothing, within the
/// modal of class `modal_class`.
pub fn focus_next_field(modal_class: &str) {
    let _ = PAGE.call("focusNextField", &[json!(modal_class)]);
}

/// Remembers what has the focus before a picker takes it.
pub fn remember_opener() {
    let _ = PAGE.call("rememberOpener", &[]);
}

/// Gives the focus back to what [`remember_opener`] remembered.
pub fn restore_opener() {
    let _ = PAGE.call("restoreOpener", &[]);
}

/// Scrolls the row `id` into view and focuses it, waiting for it to render.
pub fn reveal(id: &str) {
    let _ = PAGE.call("reveal", &[json!(id)]);
}

/// Sets the field `id` to `text` if it still reads `was`.
pub fn rewrite(id: &str, was: &str, text: &str) {
    let _ = PAGE.call("rewrite", &[json!(id), json!(was), json!(text)]);
}

/// Scrolls the option `id` into its listbox, so the keyboard position stays
/// visible.
pub fn scroll_into_view(id: &str) {
    let _ = PAGE.call("scrollIntoView", &[json!(id)]);
}

/// Scrolls the page's content to its top.
pub fn scroll_content_to_top() {
    let _ = PAGE.call("scrollContentToTop", &[]);
}

/// Scrolls the settings page's content to its top, once drawn.
pub fn scroll_settings_to_top() {
    let _ = PAGE.call("scrollSettingsToTop", &[]);
}

/// Sets the document's language.
pub fn set_language(code: &str) {
    let _ = PAGE.call("setLanguage", &[json!(code)]);
}

/// The width of the window.
pub async fn window_width() -> Option<f64> {
    PAGE.call("windowWidth", &[]).await.ok()?.as_f64()
}

/// The size of the window's viewport, `(width, height)`.
pub async fn window_size() -> Option<(f64, f64)> {
    pair(&PAGE.call("windowSize", &[]).await.ok()?)
}

/// The bottom right corner of what holds the focus, in client coordinates.
pub async fn focused_corner() -> Option<(f64, f64)> {
    pair(&PAGE.call("focusedCorner", &[]).await.ok()?)
}

/// Where the menu of the row `id` opens, `None` when the focus is not in
/// the row.
pub async fn row_anchor(id: &str) -> Option<(f64, f64)> {
    pair(&PAGE.call("rowAnchor", &[json!(id)]).await.ok()?)
}

/// Where the menu `surface` may lie, `(left, top, width, height)`.
pub async fn visible_area(surface: &str) -> Option<(f64, f64, f64, f64)> {
    let value = PAGE.call("visibleArea", &[json!(surface)]).await.ok()?;
    serde_json::from_value(value).ok()
}

/// The natural size of the picture `id`, as the browser reports it: zero
/// while it has not decoded.
pub async fn natural_size(id: &str) -> Option<(f64, f64)> {
    pair(&PAGE.call("naturalSize", &[json!(id)]).await.ok()?)
}

/// Waits for `count` frames to be drawn.
pub async fn frames(count: u32) {
    let _ = PAGE.call("frames", &[json!(count)]).await;
}

/// Waits until the page is shown: a hidden tab keeps no request open.
pub async fn when_shown() {
    let _ = PAGE.call("whenShown", &[]).await;
}

/// The text the page fetches from `address`.
pub async fn fetch_text(address: &str) -> Result<String, String> {
    let value = PAGE
        .call("fetchText", &[json!(address)])
        .await
        .map_err(|error| error.to_string())?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "not text".to_owned())
}

/// Writes `text` to the system clipboard through `navigator.clipboard`, the
/// one clipboard API available in both the browser build and the desktop
/// WebView. Whether the write reported success, so the caller shows
/// "Copied" only when it happened.
pub async fn copy(text: &str) -> bool {
    PAGE.call("copy", &[json!(text)])
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

/// A pair of numbers, the answer of a measure.
fn pair(value: &Value) -> Option<(f64, f64)> {
    Some((value.get(0)?.as_f64()?, value.get(1)?.as_f64()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measure_reads_as_a_pair_of_numbers() {
        assert_eq!(pair(&json!([3.5, 4])), Some((3.5, 4.0)));
        assert_eq!(pair(&json!(null)), None);
        assert_eq!(pair(&json!([1])), None);
    }
}
