//! The one tab bar, and the hook that keeps a page's tab in its address.

use dioxus::prelude::*;

use crate::prefs::{store, stored};
use crate::router::Route;

/// A page's tabs: each named in its address, in storage and in its label's
/// i18n key.
pub trait Tab: Copy + PartialEq + 'static {
    /// Every tab, in the bar's order; the first is the default.
    const ALL: &'static [Self];

    /// The tab's name in the address, in storage and in its label's key.
    fn key(self) -> &'static str;

    /// The tab named `key`, if any.
    fn parse(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|tab| tab.key() == key)
    }
}

/// A tab bar: one `tab` button per tab, `current` selected, its label read
/// from `labels`. Nothing is selected while `current` is unknown.
#[component]
pub fn Tabs<T: Copy + PartialEq + 'static>(
    tabs: Vec<(T, String)>,
    current: Option<T>,
    on_select: EventHandler<T>,
    /// Classes added to the bar.
    #[props(default)]
    class: String,
) -> Element {
    rsx! {
        div { class: "dict-tabs {class}", role: "tablist",
            for (index , (tab, label)) in tabs.into_iter().enumerate() {
                button {
                    key: "{index}",
                    r#type: "button",
                    role: "tab",
                    "aria-selected": current == Some(tab),
                    class: if current == Some(tab) { "dict-tab active" } else { "dict-tab" },
                    onclick: move |_| on_select.call(tab),
                    "{label}"
                }
            }
        }
    }
}

/// The tab a page shows, from its address, and the handler that chooses one.
///
/// The tab is the address's (`/tools/duplicates`, `docs/ui-common.md` §4.14):
/// `named` is what the address names, and choosing a tab goes to the address of that tab, adding a history entry, so
/// that Back and Forward, a reload and a pasted link find it. The tab chosen
/// is also kept in the browser under `storage_key`.
///
/// An address that names no tab — the sidebar's icon, a bare `/tools` — opens
/// the tab the viewer left the page on, else the first, and says it: the
/// entry is replaced by the address of that tab. The returned tab is `None`
/// until then, so no tab mounts, and asks for its data, before the one shown.
pub fn use_address_tab<T: Tab>(
    tree_id: &str,
    named: Option<T>,
    route: fn(String, T) -> Route,
    storage_key: &'static str,
) -> (Signal<Option<T>>, EventHandler<T>) {
    let nav = navigator();
    let mut tab = use_signal(|| named);
    // The address changed: what it names is the tab. (A bare address leaves
    // the tab the effect below found for it until the address says it.)
    let mut seen = use_signal(|| named);
    if *seen.peek() != named {
        seen.set(named);
        tab.set(named);
    }
    let mut tree = use_signal(|| tree_id.to_owned());
    if *tree.peek() != tree_id {
        tree.set(tree_id.to_owned());
    }
    use_effect(move || {
        if tab().is_some() {
            return;
        }
        spawn(async move {
            let stored_tab = stored(storage_key).await.as_deref().and_then(T::parse);
            // Still no tab named: the address was not replaced meanwhile.
            if tab.peek().is_none() {
                let found = stored_tab.unwrap_or(T::ALL[0]);
                // Shown at once; the address catches up.
                tab.set(Some(found));
                nav.replace(route(tree(), found));
            }
        });
    });
    let choose = use_callback(move |value: T| {
        store(storage_key, value.key());
        if *tab.peek() != Some(value) {
            nav.push(route(tree.peek().clone(), value));
        }
    });
    (tab, choose)
}
