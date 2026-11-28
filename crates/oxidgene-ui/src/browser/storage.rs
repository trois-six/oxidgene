//! The browser's storage (`storage.js`): what the interface keeps on the
//! device or for the tab. Storage that is unavailable or refused reads as
//! nothing stored, and a write it refused lasts only for the visit.

use dioxus::document::Eval;
use serde_json::json;

use super::Module;

const STORAGE: Module = Module::new("oxidgeneStorage", include_str!("storage.js"));

/// Which storage a key lives in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// The device's: kept across visits.
    Local,
    /// The tab's: kept across a reload.
    Session,
}

impl Area {
    fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Session => "session",
        }
    }
}

/// What is kept under `key`.
pub async fn read(area: Area, key: &str) -> Option<String> {
    STORAGE
        .call("get", &[json!(area.name()), json!(key)])
        .await
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
}

/// Keeps `value` under `key`.
pub fn write(area: Area, key: &str, value: &str) {
    let _ = STORAGE.call("set", &[json!(area.name()), json!(key), json!(value)]);
}

/// Forgets what is kept under `key`; the call, awaited, is done once the
/// entry is gone.
pub fn remove(area: Area, key: &str) -> Eval {
    STORAGE.call("remove", &[json!(area.name()), json!(key)])
}

/// The languages the reader prefers, best first: the stored choice, then the
/// platform's.
pub async fn languages() -> Vec<String> {
    let Ok(value) = STORAGE.call("languages", &[]).await else {
        return Vec::new();
    };
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
