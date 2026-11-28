//! Person history page: every state of a person the history kept, and their
//! current one, compared side by side, with the restore of an earlier one.
//! See `docs/ui-person-history.md`.

use dioxus::prelude::*;
use oxidgene_core::history::{RecordSnapshot, RecordType, RecordVersion};
use uuid::Uuid;

use crate::api::ApiClient;
use crate::components::confirm_dialog::ConfirmDialog;
use crate::components::empty_state::EmptyState;
use crate::components::history_diff::{
    VersionDiff, describe_entry, entry_details, format_timestamp, snapshot_name, version_label,
};
use crate::components::paged_list::use_paged_list;
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::tree_cache::use_track_current_person;
use crate::components::tree_page::{ToolPageFrame, use_tree_page};
use crate::i18n::use_i18n;
use crate::router::Route;
use crate::ui_observability::{
    UiCommand, UiPage, trace_ui_action, use_traced_resource, use_ui_load_trace,
};
use crate::writes::use_write_generations;

/// Page rendered at `/trees/:tree_id/persons/:person_id/history`: for whom
/// reads the history (`history_read`), the forbidden page for the others
/// (docs/authorization.md §11).
#[component]
pub fn PersonHistory(tree_id: String, person_id: String) -> Element {
    use_ui_load_trace(UiPage::PersonHistory);
    rsx! {
        crate::permissions::RequirePermission { permission: crate::permissions::Permission::HistoryRead,
            HistoryPage { tree_id, person_id }
        }
    }
}

#[component]
fn HistoryPage(tree_id: String, person_id: String) -> Element {
    // The trace the route opened, for the page's own resources.
    let load_trace = use_context::<crate::ui_observability::UiLoadTrace>();
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let writes = use_write_generations();

    // Kept in step with the props: the router reuses this component when
    // navigating from one person's history to another's.
    let parsed = (tree_id.parse::<Uuid>().ok(), person_id.parse::<Uuid>().ok());
    let ids = crate::utils::use_synced(parsed);
    use_track_current_person(parsed.0, parsed.1);

    // The version shown, and the one it is compared with; `None` follows the
    // current one and its predecessor.
    let mut selected = use_signal(|| None::<i32>);
    let mut compare_with = use_signal(|| None::<i32>);
    let mut confirm_restore = use_signal(|| false);
    let mut restore_error = use_signal(|| None::<String>);

    let page = use_tree_page(&tree_id);

    let api_versions = api.clone();
    let list = use_paged_list("versions", move |cursor: Option<String>| {
        let api = api_versions.clone();
        let (tid, pid) = ids();
        let _written = writes.tree_of(tid);
        async move {
            let (Some(tid), Some(pid)) = (tid, pid) else {
                return Err(i18n.t("common.invalid_ids"));
            };
            api.list_versions(tid, RecordType::Person, pid, cursor.as_deref())
                .await
                .map_err(|e| e.message(&i18n))
        }
    });
    let versions = use_memo({
        let list = list.clone();
        move || list.items()
    });
    let latest = versions.read().first().map(|v| v.version);
    let shown_number = selected().or(latest);
    let shown = shown_number.and_then(|n| versions.read().iter().find(|v| v.version == n).cloned());
    let before_number = compare_with()
        .or_else(|| shown_number.map(|n| n - 1))
        .filter(|n| *n >= 1);

    // The version compared against, fetched when it lies beyond the pages
    // loaded so far.
    let api_before = api.clone();
    let before_resource = use_traced_resource(load_trace, "compared_version", move || {
        let api = api_before.clone();
        let (tid, pid) = ids();
        let loaded = versions();
        let latest = loaded.first().map(|v| v.version);
        let wanted = compare_with().or_else(|| selected().or(latest).map(|n| n - 1));
        async move { version_numbered(&api, (tid, pid), &loaded, wanted.filter(|n| *n >= 1)?).await }
    });
    let before = before_resource
        .read()
        .clone()
        .flatten()
        .filter(|v| Some(v.version) == before_number);

    let person_name = person_name_in(&versions.read()).unwrap_or_else(|| i18n.t("common.unnamed"));
    let is_deleted = versions.read().first().is_some_and(|v| v.deleted);

    let load_more = {
        let list = list.clone();
        move |()| list.load_more()
    };

    let on_restore = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let (Some(tid), Some(pid)) = ids() else {
                return;
            };
            let Some(version) = shown_number else { return };
            spawn(async move {
                let reverted = api.revert_record(tid, RecordType::Person, pid, version);
                match trace_ui_action(UiCommand::Restore, reverted).await {
                    Ok(entry) => {
                        confirm_restore.set(false);
                        restore_error.set(None);
                        selected.set(None);
                        compare_with.set(None);
                        crate::components::toast::success(
                            crate::components::toast::restored_message(&i18n, &entry),
                        );
                    }
                    Err(error) => restore_error.set(Some(error.message(&i18n))),
                }
            });
        }
    };

    // Restoring is a scoped Editor's as little as a Guest's
    // (docs/authorization.md §3.3).
    let restores = crate::permissions::use_tree_permissions()
        .can_shared(crate::permissions::Permission::HistoryRestore);
    let can_restore = restores
        && shown
            .as_ref()
            .is_some_and(|v| !v.current && !v.deleted && v.snapshot.is_some());
    let older_versions: Vec<i32> = versions
        .read()
        .iter()
        .map(|v| v.version)
        .filter(|n| shown_number.is_some_and(|shown| *n < shown))
        .collect();

    rsx! {
        style { {PERSON_HISTORY_STYLES} }
        ToolPageFrame {
            tree_id: tree_id.clone(),
            tree_name: page.name(),
            title: i18n.t("history.breadcrumb"),
            heading: false,
            print_title: format!("{person_name} / {}", i18n.t("history.breadcrumb")),
            subject: person_name.clone(),
            crumbs: rsx! {
                if is_deleted {
                    span { class: "td-bc-link", "{person_name}" }
                } else {
                    Link {
                        to: Route::PersonDetail { tree_id: tree_id.clone(), person_id: person_id.clone() },
                        class: "td-bc-link",
                        "{person_name}"
                    }
                }
                span { class: "td-bc-sep", "/" }
            },
            selected_person_id: if is_deleted { None } else { ids().1 },
            content_class: "ph-content",
            if confirm_restore() {
                ConfirmDialog {
                    title: i18n.t("history.restore_title"),
                    message: i18n.t_args(
                        "history.restore_message",
                        &[
                            ("name", &person_name),
                            ("version", &shown_number.unwrap_or_default().to_string()),
                        ],
                    ),
                    confirm_label: i18n.t("history.restore"),
                    confirm_class: "btn btn-primary",
                    error: restore_error(),
                    on_confirm: on_restore,
                    on_cancel: move |_| {
                        confirm_restore.set(false);
                        restore_error.set(None);
                    },
                }
            }

            div { class: "ph-header",
                h1 { class: "ph-title", {i18n.t_args("history.title", &[("name", &person_name)])} }
                if is_deleted {
                    span { class: "badge ph-deleted-badge", {i18n.t("history.person_deleted")} }
                }
            }

            match &*list.first.read() {
                None => ResourceView::page(SkeletonShape::Rows).loading(),
                Some(Err(error)) => ResourceView::page(SkeletonShape::Rows).failed(error.clone(), retry_of(list.first)),
                Some(Ok(_)) if versions.read().is_empty() => rsx! {
                    EmptyState { class: "card",
                        p { {i18n.t("history.no_versions")} }
                    }
                },
                Some(Ok(_)) => rsx! {
                    div { class: "ph-layout",
                        VersionTimeline {
                            versions: versions(),
                            shown: shown_number,
                            has_more: list.has_more(),
                            loading_more: list.loading_more(),
                            on_pick: move |number| {
                                selected.set(Some(number));
                                compare_with.set(None);
                            },
                            on_more: load_more,
                        }
                        // Comparison of the selected version.
                        if let Some(shown) = shown.clone() {
                            VersionComparison {
                                shown,
                                before,
                                before_number,
                                older_versions: older_versions.clone(),
                                compare_with,
                                can_restore,
                                on_restore: move |_| {
                                    restore_error.set(None);
                                    confirm_restore.set(true);
                                },
                            }
                        }
                    }
                },
            }
        }
    }
}

/// The person's name, as the latest version naming them has it.
fn person_name_in(versions: &[RecordVersion]) -> Option<String> {
    versions.iter().find_map(|v| match &v.snapshot {
        Some(RecordSnapshot::Person(person)) => snapshot_name(person),
        _ => None,
    })
}

/// Version `wanted` of the person: from the pages `loaded`, else fetched.
async fn version_numbered(
    api: &ApiClient,
    (tid, pid): (Option<Uuid>, Option<Uuid>),
    loaded: &[RecordVersion],
    wanted: i32,
) -> Option<RecordVersion> {
    if let Some(found) = loaded.iter().find(|v| v.version == wanted) {
        return Some(found.clone());
    }
    api.get_version(tid?, RecordType::Person, pid?, wanted)
        .await
        .ok()
}

/// The versions, current first, the one `shown` highlighted, and the button
/// loading older ones when there are. Each reads as the write that produced
/// it; a first version no recorded write produced reads as the initial
/// state.
#[component]
fn VersionTimeline(
    versions: Vec<RecordVersion>,
    shown: Option<i32>,
    has_more: bool,
    loading_more: bool,
    on_pick: EventHandler<i32>,
    on_more: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        ol { class: "ph-versions",
            for version in versions.iter() {
                li { key: "{version.id}",
                    button {
                        class: if Some(version.version) == shown { "ph-version active" } else { "ph-version" },
                        onclick: {
                            let number = version.version;
                            move |_| on_pick.call(number)
                        },
                        span { class: "ph-version-number", {version_label(&i18n, version)} }
                        if let Some(entry) = &version.entry {
                            span { class: "ph-version-date", {format_timestamp(&i18n, entry.occurred_at)} }
                            span { class: "ph-version-what", {describe_entry(&i18n, entry)} }
                            if let Some(details) = entry_details(&i18n, entry) {
                                span { class: "ph-version-details", "{details}" }
                            }
                        } else {
                            span { class: "ph-version-what", {i18n.t("history.initial_state")} }
                        }
                    }
                }
            }
            if has_more {
                li {
                    button {
                        class: "btn btn-outline btn-sm ph-more",
                        disabled: loading_more,
                        onclick: move |_| on_more.call(()),
                        {i18n.t("history.load_more")}
                    }
                }
            }
        }
    }
}

/// The version `shown` against `before`, the version chosen among the older
/// ones, with the changes alone or everything, and the restore button when
/// it can be restored.
#[component]
fn VersionComparison(
    shown: RecordVersion,
    before: Option<RecordVersion>,
    before_number: Option<i32>,
    older_versions: Vec<i32>,
    compare_with: Signal<Option<i32>>,
    can_restore: bool,
    on_restore: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let mut changes_only = use_signal(|| true);
    rsx! {
        div { class: "card ph-diff",
            div { class: "ph-toolbar",
                label { class: "ph-compare",
                    span { {i18n.t("history.compare_with")} }
                    select {
                        value: before_number.map(|n| n.to_string()).unwrap_or_default(),
                        onchange: move |event| {
                            compare_with.set(event.value().parse().ok());
                        },
                        if older_versions.is_empty() {
                            option { value: "", {i18n.t("history.no_previous")} }
                        }
                        for number in older_versions.iter() {
                            option {
                                value: "{number}",
                                {i18n.t_args("history.version_n", &[("version", &number.to_string())])}
                            }
                        }
                    }
                }
                label { class: "ph-toggle",
                    input {
                        r#type: "checkbox",
                        checked: changes_only(),
                        onchange: move |event| changes_only.set(event.checked()),
                    }
                    span { {i18n.t("history.changes_only")} }
                }
                if can_restore {
                    button {
                        class: "btn btn-primary btn-sm",
                        onclick: move |_| on_restore.call(()),
                        {i18n.t("history.restore")}
                    }
                }
            }
            VersionDiff {
                before,
                after: shown,
                changes_only: changes_only(),
            }
        }
    }
}

const PERSON_HISTORY_STYLES: &str = r#"
    .ph-content { display: flex; flex-direction: column; gap: var(--space-8); }
    .ph-header { display: flex; align-items: center; gap: var(--space-6); flex-wrap: wrap; }
    .ph-title {
        font-family: var(--font-heading);
        font-size: 1.4rem;
        color: var(--text-primary);
        margin: 0;
    }
    .ph-deleted-badge { color: var(--danger-text); border-color: var(--danger); }
    .ph-layout {
        display: grid;
        grid-template-columns: minmax(220px, 280px) 1fr;
        gap: var(--space-8);
        align-items: start;
    }
    .ph-versions {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: var(--space-3);
    }
    .ph-version {
        width: 100%;
        display: flex;
        flex-direction: column;
        gap: var(--space-1);
        text-align: start;
        padding: var(--space-5) var(--space-6);
        background: var(--bg-card);
        border: 1px solid var(--border);
        border-radius: var(--radius);
        color: var(--text-primary);
        cursor: pointer;
        font-family: var(--font-sans);
    }
    .ph-version:hover { background: var(--bg-card-hover); }
    .ph-version.active { border-color: var(--orange); box-shadow: var(--shadow-sm); }
    .ph-version-number { font-weight: 700; font-size: var(--text-85); }
    .ph-version-date { font-size: var(--text-75); color: var(--text-muted); }
    .ph-version-what { font-size: var(--text-80); color: var(--text-secondary); }
    .ph-version-details { font-size: var(--text-75); color: var(--text-muted); }
    .ph-more { align-self: flex-start; }
    .ph-diff { display: flex; flex-direction: column; gap: var(--space-7); min-width: 0; }
    .ph-toolbar {
        display: flex;
        align-items: center;
        gap: var(--space-8);
        flex-wrap: wrap;
    }
    .ph-toolbar .btn { margin-inline-start: auto; }
    .ph-compare, .ph-toggle {
        display: inline-flex;
        align-items: center;
        gap: var(--space-4);
        font-size: var(--text-85);
        color: var(--text-secondary);
        white-space: nowrap;
    }

    @media (max-width: 768px) {
        .ph-layout { grid-template-columns: 1fr; }
        .ph-versions { flex-direction: row; overflow-x: auto; }
        .ph-versions li { flex: 0 0 200px; }
    }
"#;
