//! Modal-based couple/family edit form (spec §16).
//!
//! Body is divided into: Union (its events, each opening into its editor),
//! Children (with staged detach, applied on Save), Person 1 / Person 2
//! (collapsible, embedding the full person edit fields). Footer holds
//! Delete couple (removes the union only — persons remain in the tree)
//! plus Cancel / Save.

use oxidgene_contract::family::NewChild;
use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use uuid::Uuid;

use crate::api::{ApiClient, ApiError};
use crate::components::date_input::{DateInput, DateParts, format_event_date};
use crate::components::empty_state::EmptyState;
use crate::components::media_gallery::{MediaGallery, MediaOwner};
use crate::components::modal::Modal;
use crate::components::person_form::{
    DeleteSection, EventEditor, EventExtras, EventOwner, FormSection, NotesSource, PersonForm,
    create_event_body, render_add_toggle, render_choice_group, render_notes_source_fields,
    render_spouse_age_fields, save_notes_source, spouse_ages_from_form,
};
use crate::components::place_input::{render_place_input, resolve_place};
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::search_person::SearchPerson;
use crate::components::text_field::TextInput;
use crate::i18n::{I18n, use_i18n};
use crate::permissions::{IfCan, Permission};
use crate::ui_observability::use_ui_resource;
use crate::utils::{
    child_type_label_key, event_type_label_key, event_type_value, opt_str, parse_event_type,
    resolve_name,
};
use crate::writes::use_write_generations;
use oxidgene_core::types::{
    Event as StoredEvent, Family, FamilyChild, FamilySpouse, PersonName, SpouseAge,
};
use oxidgene_core::{ChildType, EventType, Privacy};

// ── Props ────────────────────────────────────────────────────────────────

#[derive(Props, Clone, PartialEq)]
pub struct UnionFormProps {
    /// Tree ID.
    pub tree_id: Uuid,
    /// Family ID to edit.
    pub family_id: Uuid,
    /// Called when the form is closed. What it wrote, the views showing the
    /// couple read again by themselves (docs/architecture.md §5.1).
    pub on_close: EventHandler<()>,
}

// ── Component ────────────────────────────────────────────────────────────

/// Modal couple/family edit form.
#[component]
pub fn UnionForm(props: UnionFormProps) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let written = use_write_generations();

    let tid = props.tree_id;
    let fid = props.family_id;
    // A couple has a privacy of its own: a living pair's marriage is a fact
    // about two living people, and withholding both their person records does
    // not withhold the union that names them.
    let privacy_val = use_signal(|| Privacy::Default);
    let open_privacy = use_signal(|| true);

    // ── State ──
    let save_error = use_signal(|| None::<String>);

    // Which union event row is expanded into its full editor.
    let open_union_event = use_signal(|| None::<Uuid>);
    let show_add_union_event = use_signal(|| false);
    let new_union_event = use_new_union_event();

    // Add child linking mode.
    let show_add_child = use_signal(|| false);

    // Section fold state. The union's own blocks open with the form; the two
    // person blocks stay closed, since each mounts a whole PersonForm with its
    // own fetches — opening both by default would load the couple twice over.
    let open_union = use_signal(|| true);
    let open_children = use_signal(|| true);
    let open_media = use_signal(|| true);
    let show_person1 = use_signal(|| false);
    let show_person2 = use_signal(|| false);

    // Staged child detach (applied on Save).
    let pending_detach = use_signal(HashSet::<Uuid>::new);
    let confirm_detach_id = use_signal(|| None::<Uuid>);

    // Delete couple state (the confirmation itself lives in DeleteSection).
    let delete_error = use_signal(|| None::<String>);
    let deleting = use_signal(|| false);
    let saving = use_signal(|| false);

    // ── Resources ──

    // Seeded once from the stored row: re-seeding on every render would fight
    // the user's own clicks.
    let family_resource = use_ui_resource("family", {
        let api = api.clone();
        move || {
            let api = api.clone();
            async move { api.get_family(tid, fid).await.ok() }
        }
    });
    use_seed_privacy(family_resource, privacy_val);

    let spouses_resource = use_ui_resource("family_spouses", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = written.tree(tid);
            async move { api.list_family_spouses(tid, fid).await }
        }
    });
    let children_resource = use_ui_resource("family_children", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = written.tree(tid);
            async move { api.list_family_children(tid, fid).await }
        }
    });
    let events_resource = use_ui_resource("family_events", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = written.tree(tid);
            async move { api.list_events(tid, None, Some(fid)).await }
        }
    });
    // The names of the places the union's events sit on — the only places
    // the form shows without being asked; suggestions come from the server.
    let places_resource = use_ui_resource("places", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let ids = match &*events_resource.read() {
                Some(Ok(events)) => oxidgene_core::collections::sorted_unique(
                    events.iter().filter_map(|event| event.place_id),
                ),
                _ => Vec::new(),
            };
            async move { api.places_by_ids(tid, &ids).await }
        }
    });
    // Names only for the spouses and children shown in this modal, in one
    // request once both lists are in.
    let names_resource = use_ui_resource("family_names", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = written.tree(tid);
            let members = family_members(&spouses_resource.read(), &children_resource.read());
            async move {
                match members {
                    Some(ids) => api.person_names(tid, &ids).await,
                    None => Ok(HashMap::new()),
                }
            }
        }
    });
    use_open_marriage(events_resource, open_union_event, show_add_union_event);

    // ── Derived data ──

    let union_events: Vec<StoredEvent> = match &*events_resource.read() {
        Some(Ok(events)) => events
            .iter()
            .filter(|e| is_union_event(e.event_type))
            .cloned()
            .collect(),
        _ => vec![],
    };
    let place_options: Vec<(String, String)> = match &*places_resource.read() {
        Some(Ok(places)) => places
            .iter()
            .map(|p| (p.id.to_string(), p.name.clone()))
            .collect(),
        _ => vec![],
    };
    let names: HashMap<Uuid, Vec<PersonName>> = match &*names_resource.read() {
        Some(Ok(map)) => map.clone(),
        _ => HashMap::new(),
    };
    // Spouses sorted by sort_order — drives the header title and Person 1/2 blocks.
    let spouses: Vec<FamilySpouse> = match &*spouses_resource.read() {
        Some(Ok(spouses)) => {
            let mut v = spouses.clone();
            v.sort_by_key(|s| s.sort_order);
            v
        }
        _ => vec![],
    };
    let couple_title = couple_title(&spouses, &names, &i18n);

    let scope = FormScope {
        api: api.clone(),
        i18n,
        tid,
        fid,
        writes: Writes { save_error },
    };
    let spouse_names: Vec<(Uuid, String)> = spouses
        .iter()
        .map(|s| (s.person_id, resolve_name(s.person_id, &names, &i18n)))
        .collect();
    let events_section = UnionEventsSection {
        scope: scope.clone(),
        spouses: spouse_names,
        events: &union_events,
        place_options: &place_options,
        new_event: new_union_event,
        show_add: show_add_union_event,
        open_event: open_union_event,
    };
    let children_section = ChildrenSection {
        scope: scope.clone(),
        names: &names,
        show_add: show_add_child,
        pending_detach,
        confirm_detach: confirm_detach_id,
    };
    let union_event_choices = union_event_choices(&union_events, &i18n);

    // ── Render ──

    rsx! {
        Modal {
            class: "union-form-modal",
            label: couple_title.clone(),
            on_close: props.on_close,
            on_key: move |e: KeyboardEvent| {
                if e.key() == Key::Enter {
                    crate::browser::page::focus_next_field("union-form-modal");
                }
            },

            // Header
            div { class: "union-form-header",
                div {
                    h2 { "{couple_title}" }
                    span { class: "pf-subtitle", {i18n.t("union_form.subtitle_edit")} }
                }
                div { class: "uf-header-actions",
                    button {
                        class: "person-form-close",
                        onclick: move |_| props.on_close.call(()),
                        "x"
                    }
                }
            }

            if let Some(err) = save_error() {
                div { class: "error-msg error-msg-inset", "{err}" }
            }

            div { class: "union-form-body",
                // ── Person 1 / Person 2 blocks ──
                // Each mounts a whole PersonForm with its own fetches, so
                // both stay closed by default — opening them eagerly would
                // load the couple twice over.
                {spouse_section(&scope, spouses.first(), "union_form.person1", show_person1, &names)}
                {spouse_section(&scope, spouses.get(1), "union_form.person2", show_person2, &names)}

                // ── Union block ──
                FormSection {
                    title: i18n.t("union_form.events"),
                    open: open_union,
                    action: render_add_toggle(
                        i18n.t("union_form.add_event"),
                        i18n.t("common.cancel"),
                        show_add_union_event,
                    ),
                    {events_section.render()}
                }

                // ── Children block ──
                FormSection {
                    title: i18n.t("union_form.children"),
                    open: open_children,
                    action: render_add_toggle(
                        i18n.t("union_form.add_child"),
                        i18n.t("common.cancel"),
                        show_add_child,
                    ),
                    {children_section.render(children_resource)}
                }

                // ── Privacy ── to whom may change it (`privacy_edit`).
                IfCan { permission: Permission::PrivacyEdit,
                    FormSection { title: i18n.t("union_form.privacy"), open: open_privacy,
                        {privacy_choice(&scope, privacy_val)}
                    }
                }

                // ── Media ──
                // In the body and above the delete button, exactly where
                // a person's documents are: a couple's papers are the same
                // kind of thing as a person's, and reaching them through a
                // separate button in the header made them look like a
                // different feature.
                FormSection { title: i18n.t("media.section"), open: open_media,
                    MediaGallery {
                        tree_id: tid,
                        owner: MediaOwner::Family(fid),
                        events: union_event_choices,
                    }
                }

                // ── Delete couple ──
                // No section header and no rule above it, as in person_form:
                // the button already says what it does.
                DeleteSection {
                    button_label: i18n.t("union_form.delete_couple"),
                    title: i18n.t("union_form.delete_confirm_title"),
                    message: i18n.t("union_form.delete_confirm_message"),
                    confirm_label: i18n.t("union_form.delete_confirm_button"),
                    busy_label: i18n.t("union_form.deleting"),
                    deleting: deleting(),
                    error: delete_error(),
                    on_confirm: scope.delete_couple(deleting, delete_error, props.on_close),
                }
            }

            // ── Fixed footer ──
            div { class: "uf-footer",
                div { class: "uf-footer-right",
                    button {
                        class: "btn btn-outline",
                        r#type: "button",
                        onclick: move |_| props.on_close.call(()),
                        {i18n.t("common.cancel")}
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        disabled: saving(),
                        onclick: scope.apply_detachments(children_resource, pending_detach, saving, props.on_close),
                        if saving() { {i18n.t("common.saving")} } else { {i18n.t("common.save")} }
                    }
                }
            }
        }
    }
}

/// Seeds the privacy choice once from the stored family.
fn use_seed_privacy(family: Resource<Option<Family>>, mut privacy: Signal<Privacy>) {
    let mut loaded = use_signal(|| false);
    use_effect(move || {
        if let Some(Some(family)) = &*family.read()
            && !*loaded.peek()
        {
            privacy.set(family.privacy);
            loaded.set(true);
        }
    });
}

/// The links to delete to detach the children staged by person: the family's
/// child endpoint names the link between family and child, not the person.
fn links_to_detach(children: &[FamilyChild], staged_persons: &HashSet<Uuid>) -> Vec<Uuid> {
    children
        .iter()
        .filter(|child| staged_persons.contains(&child.person_id))
        .map(|child| child.id)
        .collect()
}

/// The family's spouses and children, once both lists are loaded.
fn family_members(
    spouses: &Option<Result<Vec<FamilySpouse>, ApiError>>,
    children: &Option<Result<Vec<FamilyChild>, ApiError>>,
) -> Option<Vec<Uuid>> {
    let (Some(spouses), Some(children)) = (spouses, children) else {
        return None;
    };
    let spouses = spouses.iter().flatten().map(|spouse| spouse.person_id);
    let children = children.iter().flatten().map(|child| child.person_id);
    Some(spouses.chain(children).collect())
}

/// The modal's title: the spouses' names, or a generic title without them.
fn couple_title(
    spouses: &[FamilySpouse],
    names: &HashMap<Uuid, Vec<PersonName>>,
    i18n: &I18n,
) -> String {
    match spouses {
        [] => i18n.t("union_form.title"),
        [only] => resolve_name(only.person_id, names, i18n),
        [first, second, ..] => format!(
            "{} & {}",
            resolve_name(first.person_id, names, i18n),
            resolve_name(second.person_id, names, i18n)
        ),
    }
}

/// Whether an event starts a couple: the one the form opens with.
fn is_marriage_like(event_type: EventType) -> bool {
    matches!(
        event_type,
        EventType::Marriage
            | EventType::Engagement
            | EventType::MarriageBann
            | EventType::MarriageContract
            | EventType::MarriageLicense
            | EventType::MarriageSettlement
    )
}

/// The union events offered when adding one, core ones first.
const CORE_UNION_EVENTS: [EventType; 11] = [
    EventType::Marriage,
    EventType::Divorce,
    EventType::Annulment,
    EventType::Engagement,
    EventType::MarriageBann,
    EventType::MarriageContract,
    EventType::MarriageLicense,
    EventType::MarriageSettlement,
    EventType::CivilUnion,
    EventType::Separation,
    EventType::DivorceFiled,
];
const OPTIONAL_UNION_EVENTS: [EventType; 7] = [
    EventType::Residence,
    EventType::Census,
    EventType::Emigration,
    EventType::Immigration,
    EventType::Will,
    EventType::Probate,
    EventType::Other,
];

/// Whether an event is one this form lists as the union's.
fn is_union_event(event_type: EventType) -> bool {
    matches!(
        event_type,
        EventType::Marriage
            | EventType::Divorce
            | EventType::Annulment
            | EventType::Engagement
            | EventType::MarriageBann
            | EventType::MarriageContract
            | EventType::MarriageLicense
            | EventType::MarriageSettlement
            | EventType::CivilUnion
            | EventType::Separation
            | EventType::DivorceFiled
            | EventType::Residence
            | EventType::Census
            | EventType::Emigration
            | EventType::Immigration
            | EventType::Will
            | EventType::Probate
            | EventType::Other
    )
}

/// The union's events as (id, label) pairs — what the media gallery offers
/// when asking which event a certificate documents.
fn union_event_choices(events: &[StoredEvent], i18n: &I18n) -> Vec<(Uuid, String)> {
    events
        .iter()
        .map(|ev| {
            let kind = i18n.t(event_type_label_key(ev.event_type));
            let date = format_event_date(i18n, ev);
            let label = if date.is_empty() {
                kind
            } else {
                format!("{kind} — {date}")
            };
            (ev.id, label)
        })
        .collect()
}

/// What every write in the form does once it lands: clear or show the
/// error. The form's lists and the views behind it read again by
/// themselves (docs/architecture.md §5.1).
#[derive(Clone, Copy)]
struct Writes {
    save_error: Signal<Option<String>>,
}

impl Writes {
    /// Settles a write, handing back its value when it landed.
    fn settle<T>(mut self, result: Result<T, String>) -> Option<T> {
        match result {
            Ok(value) => {
                self.save_error.set(None);
                Some(value)
            }
            Err(error) => {
                self.save_error.set(Some(error));
                None
            }
        }
    }
}

/// The family the form edits, and how its writes land.
#[derive(Clone)]
struct FormScope {
    api: ApiClient,
    i18n: I18n,
    tid: Uuid,
    fid: Uuid,
    writes: Writes,
}

impl FormScope {
    /// Validates an event's date and resolves its place.
    async fn event_place(&self, parts: &DateParts, place: &str) -> Result<Option<Uuid>, String> {
        if let Some(key) = parts.validate() {
            return Err(self.i18n.t(key));
        }
        resolve_place(&self.api, self.tid, place, self.i18n.0.reference_code())
            .await
            .map_err(|e| e.message(&self.i18n))
    }

    /// Links an existing person as a child of the couple.
    fn add_child(&self, mut show_add_child: Signal<bool>) -> impl FnMut(Uuid) + 'static {
        let scope = self.clone();
        move |person_id: Uuid| {
            let scope = scope.clone();
            spawn(async move {
                let body = NewChild {
                    person_id: person_id.into(),
                    child_type: ChildType::Biological,
                    sort_order: 0,
                };
                let added = scope.api.add_child(scope.tid, scope.fid, &body).await;
                if scope
                    .writes
                    .settle(added.map_err(|e| e.message(&scope.i18n)))
                    .is_some()
                {
                    show_add_child.set(false);
                }
            });
        }
    }

    /// Removes one of the union's events.
    fn delete_event(&self, event_id: Uuid) -> impl FnMut(Event<MouseData>) + 'static {
        let scope = self.clone();
        move |_| {
            let scope = scope.clone();
            spawn(async move {
                let deleted = scope.api.delete_event(scope.tid, event_id).await;
                scope
                    .writes
                    .settle(deleted.map_err(|e| e.message(&scope.i18n)));
            });
        }
    }

    /// Applies the staged child detachments, then closes.
    fn apply_detachments(
        &self,
        children: Resource<Result<Vec<FamilyChild>, ApiError>>,
        pending_detach: Signal<HashSet<Uuid>>,
        mut saving: Signal<bool>,
        on_close: EventHandler<()>,
    ) -> impl FnMut(Event<MouseData>) + 'static {
        let scope = self.clone();
        move |_| {
            let scope = scope.clone();
            let mut save_error = scope.writes.save_error;
            let to_detach = match &*children.read() {
                Some(Ok(children)) => links_to_detach(children, &pending_detach.read()),
                _ => Vec::new(),
            };
            spawn(async move {
                saving.set(true);
                for link_id in to_detach {
                    if let Err(e) = scope.api.remove_child(scope.tid, scope.fid, link_id).await {
                        save_error.set(Some(e.message(&scope.i18n)));
                        saving.set(false);
                        return;
                    }
                }
                saving.set(false);
                crate::components::toast::success(scope.i18n.t("toast.saved"));
                on_close.call(());
            });
        }
    }

    /// Deletes the couple — the union only, the persons remain in the tree.
    fn delete_couple(
        &self,
        mut deleting: Signal<bool>,
        mut delete_error: Signal<Option<String>>,
        on_close: EventHandler<()>,
    ) -> impl FnMut(()) + 'static {
        let scope = self.clone();
        move |()| {
            let scope = scope.clone();
            spawn(async move {
                deleting.set(true);
                delete_error.set(None);
                match scope.api.delete_family(scope.tid, scope.fid).await {
                    Ok(_) => {
                        crate::components::toast::success(scope.i18n.t("toast.couple_deleted"));
                        on_close.call(());
                    }
                    Err(e) => {
                        delete_error.set(Some(e.message(&scope.i18n)));
                        deleting.set(false);
                    }
                }
            });
        }
    }
}

/// One spouse's block, embedding their whole person form.
fn spouse_section(
    scope: &FormScope,
    spouse: Option<&FamilySpouse>,
    key: &str,
    open: Signal<bool>,
    names: &HashMap<Uuid, Vec<PersonName>>,
) -> Element {
    let Some(spouse_id) = spouse.map(|spouse| spouse.person_id) else {
        return rsx! {};
    };
    let i18n = scope.i18n;
    let name = resolve_name(spouse_id, names, &i18n);
    rsx! {
        FormSection { title: i18n.t_args(key, &[("name", &name)]), open,
            PersonForm {
                tree_id: scope.tid,
                person_id: Some(spouse_id),
                embedded: true,
                on_close: move |_| {},
            }
        }
    }
}

/// The couple's privacy choice, saved as soon as it changes.
fn privacy_choice(scope: &FormScope, mut privacy: Signal<Privacy>) -> Element {
    let i18n = scope.i18n;
    let (api, tid, fid) = (scope.api.clone(), scope.tid, scope.fid);
    let mut save_error = scope.writes.save_error;
    render_choice_group(
        &[
            (Privacy::Default, i18n.t("privacy.default")),
            (Privacy::Public, i18n.t("privacy.public")),
            (Privacy::Private, i18n.t("privacy.private")),
        ],
        privacy,
        move |previous: Privacy| {
            let api = api.clone();
            let chosen = privacy();
            spawn(async move {
                // A refused change puts the choice back to what the server
                // still holds, and says why.
                match api.update_family_privacy(tid, fid, chosen).await {
                    Ok(_) => save_error.set(None),
                    Err(e) => {
                        privacy.set(previous);
                        save_error.set(Some(e.message(&i18n)));
                    }
                }
            });
        },
    )
}

/// Opens the marriage's full editor once the events are read, or, for a
/// union without any event yet, the form adding one, set to a marriage.
/// Once only: the user's own clicks are not undone by a reload.
fn use_open_marriage(
    events: Resource<Result<Vec<StoredEvent>, ApiError>>,
    mut open_event: Signal<Option<Uuid>>,
    mut show_add: Signal<bool>,
) {
    let mut opened = use_signal(|| false);
    use_effect(move || {
        let Some(Ok(events)) = &*events.read() else {
            return;
        };
        if *opened.peek() {
            return;
        }
        let union_events: Vec<&StoredEvent> = events
            .iter()
            .filter(|ev| is_union_event(ev.event_type))
            .collect();
        match union_events
            .iter()
            .find(|ev| is_marriage_like(ev.event_type))
        {
            Some(marriage) => open_event.set(Some(marriage.id)),
            None if union_events.is_empty() => show_add.set(true),
            None => {}
        }
        opened.set(true);
    });
}

/// The fields of a union event being added.
#[derive(Clone, Copy)]
struct NewUnionEvent {
    kind: Signal<EventType>,
    parts: Signal<DateParts>,
    place: Signal<String>,
    desc: Signal<String>,
    notes: Signal<String>,
    source: Signal<String>,
    /// The age typed for each spouse.
    ages: Signal<HashMap<Uuid, String>>,
}

fn use_new_union_event() -> NewUnionEvent {
    NewUnionEvent {
        kind: use_signal(|| EventType::Marriage),
        parts: use_signal(DateParts::default),
        place: use_signal(String::new),
        desc: use_signal(String::new),
        notes: use_signal(String::new),
        source: use_signal(String::new),
        ages: use_signal(HashMap::new),
    }
}

impl NewUnionEvent {
    /// Empties the fields for the next event, keeping its kind.
    fn clear(mut self) {
        self.parts.set(DateParts::default());
        self.place.set(String::new());
        self.desc.set(String::new());
        self.notes.set(String::new());
        self.source.set(String::new());
        self.ages.set(HashMap::new());
    }

    /// Creates the event, with its spouses' ages, notes and source.
    fn create(
        self,
        scope: &FormScope,
        spouses: &[(Uuid, String)],
        mut show_add: Signal<bool>,
    ) -> impl FnMut(Event<MouseData>) + 'static {
        let scope = scope.clone();
        let spouses = spouses.to_vec();
        move |_| {
            let scope = scope.clone();
            let ages = match spouse_ages_from_form(&spouses, &self.ages.read()) {
                Ok(ages) => ages,
                Err(key) => {
                    scope.writes.settle(Err::<(), _>(scope.i18n.t(key)));
                    return;
                }
            };
            let kind = (self.kind)();
            let parts = (self.parts)();
            let place = (self.place)();
            let desc = (self.desc)().trim().to_string();
            let notes = (self.notes)().trim().to_string();
            let source = (self.source)();
            spawn(async move {
                let created = create_union_event(&scope, kind, &parts, &place, &desc, ages).await;
                let Some(event_id) = scope.writes.settle(created) else {
                    return;
                };
                // Family events carry no person: their notes and source are
                // reached through the event itself.
                let _ = save_notes_source(
                    &scope.api,
                    scope.tid,
                    None,
                    Some(event_id),
                    &notes,
                    &source,
                    &NotesSource::default(),
                )
                .await;
                show_add.set(false);
                self.clear();
            });
        }
    }
}

/// Creates one union event, handing back its id.
async fn create_union_event(
    scope: &FormScope,
    kind: EventType,
    parts: &DateParts,
    place: &str,
    desc: &str,
    spouse_ages: Vec<SpouseAge>,
) -> Result<Uuid, String> {
    let place_id = scope.event_place(parts, place).await?;
    let body = create_event_body(
        kind,
        parts,
        place_id,
        EventOwner::Family(scope.fid),
        opt_str(desc),
        EventExtras {
            spouse_ages,
            ..Default::default()
        },
    );
    scope
        .api
        .create_event(scope.tid, &body)
        .await
        .map(|ev| ev.id)
        .map_err(|e| e.message(&scope.i18n))
}

/// The union block: its events, each opening into its full editor, and the
/// form adding one.
struct UnionEventsSection<'a> {
    scope: FormScope,
    /// The couple (person, name), whose ages a family event may give.
    spouses: Vec<(Uuid, String)>,
    events: &'a [StoredEvent],
    place_options: &'a [(String, String)],
    new_event: NewUnionEvent,
    show_add: Signal<bool>,
    open_event: Signal<Option<Uuid>>,
}

impl UnionEventsSection<'_> {
    fn render(&self) -> Element {
        let i18n = self.scope.i18n;
        rsx! {
            if self.events.is_empty() && !(self.show_add)() {
                EmptyState {
                    p { {i18n.t("union_form.no_events")} }
                }
            }
            for evt in self.events.iter() {
                {self.event_row(evt)}
            }
            if (self.show_add)() {
                {self.add_form()}
            }
        }
    }

    /// The name of an event's place, if it has one.
    fn place_name(&self, evt: &StoredEvent) -> String {
        let Some(id) = evt.place_id.map(|id| id.to_string()) else {
            return String::new();
        };
        self.place_options
            .iter()
            .find(|(pid, _)| *pid == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_default()
    }

    fn event_row(&self, evt: &StoredEvent) -> Element {
        let i18n = self.scope.i18n;
        let eid = evt.id;
        let et = i18n.t(event_type_label_key(evt.event_type));
        let date = format_event_date(&i18n, evt);
        let desc = evt.description.clone().unwrap_or_default();
        // What the row says without opening it: a residence often has only
        // its place.
        let place = self.place_name(evt);
        let mut open_event = self.open_event;
        let open = open_event() == Some(eid);
        let writes = self.scope.writes;
        rsx! {
            div {
                class: if open { "person-form-item pf-ns-open" } else { "person-form-item" },
                div { class: "person-form-item-info",
                    span { class: "badge", "{et}" }
                    if !desc.is_empty() { span { "{desc}" } }
                    if !date.is_empty() { span { class: "text-muted", "{date}" } }
                    if !place.is_empty() { span { class: "text-muted", "@ {place}" } }
                }
                div { class: "person-form-item-actions",
                    button {
                        class: if open { "pf-row-btn is-active" } else { "pf-row-btn" },
                        r#type: "button",
                        onclick: move |_| open_event.set((!open).then_some(eid)),
                        {i18n.t("common.edit")}
                    }
                    button {
                        class: "pf-row-btn is-danger",
                        r#type: "button",
                        onclick: self.scope.delete_event(eid),
                        {i18n.t("common.remove")}
                    }
                }
            }
            if open {
                EventEditor {
                    tree_id: self.scope.tid,
                    person_id: None,
                    event: evt.clone(),
                    description_label: i18n.t("person_form.description"),
                    place_options: self.place_options.to_vec(),
                    spouses: self.spouses.clone(),
                    // Saved, the event folds back into its row.
                    on_saved: move |_| {
                        open_event.set(None);
                        writes.settle(Ok::<_, String>(()));
                    },
                }
            }
        }
    }

    fn add_form(&self) -> Element {
        let i18n = self.scope.i18n;
        let NewUnionEvent {
            mut kind,
            parts,
            place,
            mut desc,
            notes,
            source,
            ages,
        } = self.new_event;
        rsx! {
            div { class: "pf-subform",
                div { class: "form-row",
                    div { class: "form-group",
                        label { {i18n.t("person_form.type")} }
                        select {
                            value: event_type_value(kind()),
                            oninput: move |e: Event<FormData>| kind.set(parse_event_type(&e.value())),
                            optgroup { label: "{i18n.t(\"union_form.core_events\")}",
                                for et in CORE_UNION_EVENTS {
                                    option { value: event_type_value(et), {i18n.t(event_type_label_key(et))} }
                                }
                            }
                            optgroup { label: "{i18n.t(\"union_form.optional_events\")}",
                                for et in OPTIONAL_UNION_EVENTS {
                                    option { value: event_type_value(et), {i18n.t(event_type_label_key(et))} }
                                }
                            }
                        }
                    }
                    div { class: "form-group",
                        label { {i18n.t("person_form.date")} }
                        DateInput { parts, i18n, on_change: move |()| {} }
                    }
                }
                div { class: "form-row",
                    {render_place_input(&i18n, self.scope.tid, place, self.place_options, || {})}
                    div { class: "form-group",
                        label { {i18n.t("person_form.description")} }
                        TextInput {
                            r#type: "text",
                            value: "{desc}",
                            on_input: move |text: String| desc.set(text),
                        }
                    }
                }
                div { class: "form-row",
                    {render_spouse_age_fields(&i18n, &self.spouses, ages)}
                }
                {render_notes_source_fields(&i18n, self.scope.tid, notes, source, || {})}
                button {
                    class: "pf-confirm-btn",
                    r#type: "button",
                    onclick: self.new_event.create(&self.scope, &self.spouses, self.show_add),
                    {i18n.t("person.create_event")}
                }
            }
        }
    }
}

/// The children block: linking one, and detaching them on Save.
struct ChildrenSection<'a> {
    scope: FormScope,
    names: &'a HashMap<Uuid, Vec<PersonName>>,
    show_add: Signal<bool>,
    pending_detach: Signal<HashSet<Uuid>>,
    confirm_detach: Signal<Option<Uuid>>,
}

impl ChildrenSection<'_> {
    fn render(&self, children: Resource<Result<Vec<FamilyChild>, ApiError>>) -> Element {
        let i18n = self.scope.i18n;
        let mut show_add = self.show_add;
        let view =
            ResourceView::section(SkeletonShape::Lines).labelled("union_form.loading_children");
        let retry = retry_of(children);
        let children = &*children.read();
        rsx! {
            if show_add() {
                div { class: "linking-panel",
                    p { class: "linking-panel-title", {i18n.t("union_form.link_or_create")} }
                    SearchPerson {
                        tree_id: self.scope.tid,
                        placeholder: i18n.t("union_form.search_child"),
                        on_select: self.scope.add_child(show_add),
                        on_cancel: move |_| show_add.set(false),
                    }
                }
            }
            match children {
                Some(Ok(children)) if children.is_empty() => rsx! {
                    EmptyState {
                        p { {i18n.t("union_form.no_children")} }
                    }
                },
                Some(Ok(children)) => rsx! {
                    for child in children.iter() {
                        {self.child_row(child)}
                    }
                },
                Some(Err(e)) => view.failed(e.message(&i18n), retry),
                None => view.loading(),
            }
        }
    }

    /// A child's row, or the confirmation of their detachment.
    fn child_row(&self, child: &FamilyChild) -> Element {
        let i18n = self.scope.i18n;
        let cid = child.person_id;
        let name = resolve_name(cid, self.names, &i18n);
        let mut pending_detach = self.pending_detach;
        let mut confirm_detach = self.confirm_detach;
        if confirm_detach() == Some(cid) {
            return rsx! {
                div { class: "uf-child-detach-confirm",
                    p { {i18n.t_args("union_form.detach_confirm_title", &[("name", &name)])} }
                    p { {i18n.t_args("union_form.detach_confirm_message", &[("name", &name)])} }
                    div { class: "pf-delete-confirm-actions",
                        button {
                            class: "btn btn-outline btn-sm",
                            r#type: "button",
                            onclick: move |_| confirm_detach.set(None),
                            {i18n.t("common.cancel")}
                        }
                        button {
                            class: "btn btn-danger btn-sm",
                            r#type: "button",
                            onclick: move |_| {
                                pending_detach.write().insert(cid);
                                confirm_detach.set(None);
                            },
                            {i18n.t("union_form.detach_confirm_button")}
                        }
                    }
                }
            };
        }
        let ct = i18n.t(child_type_label_key(child.child_type));
        let is_pending = pending_detach().contains(&cid);
        rsx! {
            div { class: if is_pending { "uf-child-row pending-detach" } else { "uf-child-row" },
                div { class: "uf-child-avatar", "\u{1F464}" }
                div { class: "uf-child-info",
                    span { class: "badge", "{ct}" }
                    strong { "{name}" }
                }
                if is_pending {
                    button {
                        class: "btn btn-outline btn-sm",
                        r#type: "button",
                        onclick: move |_| {
                            pending_detach.write().remove(&cid);
                        },
                        {i18n.t("union_form.undo_detach")}
                    }
                } else {
                    button {
                        class: "btn btn-danger btn-sm",
                        r#type: "button",
                        onclick: move |_| confirm_detach.set(Some(cid)),
                        {i18n.t("union_form.detach_button")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type the union's picker offers reads back as itself, and is
    /// one the form then lists among the union's events.
    #[test]
    fn every_offered_union_event_round_trips_through_the_picker() {
        for et in CORE_UNION_EVENTS.into_iter().chain(OPTIONAL_UNION_EVENTS) {
            assert_eq!(parse_event_type(event_type_value(et)), et);
            assert!(is_union_event(et) || et == EventType::Other, "{et:?}");
        }
    }

    /// What the union block held open at each render: the event whose
    /// editor is open, whether the form adding one is shown, and the event
    /// the user saw opened, then folded.
    type OpenSeen = (Option<Uuid>, bool, Option<Uuid>);

    /// Probe of what the union block holds open after each render.
    #[derive(Clone, Default)]
    struct OpenProbe(std::rc::Rc<std::cell::RefCell<Vec<OpenSeen>>>);

    impl PartialEq for OpenProbe {
        fn eq(&self, other: &Self) -> bool {
            std::rc::Rc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Props, Clone, PartialEq)]
    struct OpenHost {
        probe: OpenProbe,
        with_marriage: bool,
    }

    fn marriage(id: u128) -> StoredEvent {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "tree_id": Uuid::from_u128(1),
            "event_type": EventType::Marriage,
            "date_qualifier": oxidgene_core::DateQualifier::Exact,
            "calendar": oxidgene_core::Calendar::Gregorian,
            "date_value": "12 JUN 1850",
            "family_id": Uuid::from_u128(2),
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
        }))
        .unwrap()
    }

    fn open_host(props: OpenHost) -> Element {
        let with_marriage = props.with_marriage;
        let events = crate::ui_observability::use_ui_resource("test_events", move || async move {
            Ok::<_, ApiError>(if with_marriage {
                vec![marriage(7)]
            } else {
                Vec::new()
            })
        });
        let mut open_event = use_signal(|| None::<Uuid>);
        let show_add = use_signal(|| false);
        use_open_marriage(events, open_event, show_add);
        // The user folds the marriage once it opened: no later render may
        // open it again.
        let mut folded = use_signal(|| None::<Uuid>);
        use_effect(move || {
            let already = folded.peek().is_some();
            if let (Some(opened), false) = (open_event(), already) {
                folded.set(Some(opened));
                open_event.set(None);
            }
        });
        props
            .probe
            .0
            .borrow_mut()
            .push((open_event(), show_add(), folded()));
        rsx! {}
    }

    async fn settle(dom: &mut VirtualDom) {
        dom.rebuild_in_place();
        for _ in 0..8 {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(50), dom.wait_for_work())
                .await;
            dom.render_immediate(&mut dioxus::core::NoOpMutations);
        }
    }

    /// The stored marriage opens into its full editor once, and folding it
    /// is not undone by the renders that follow.
    #[tokio::test]
    async fn the_marriage_opens_once_into_its_full_editor() {
        let probe = OpenProbe::default();
        let props = OpenHost {
            probe: probe.clone(),
            with_marriage: true,
        };
        let mut dom = VirtualDom::new_with_props(open_host, props);
        settle(&mut dom).await;
        assert_eq!(
            probe.0.borrow().last(),
            Some(&(None, false, Some(Uuid::from_u128(7))))
        );
    }

    /// A union without any event opens the form adding one.
    #[tokio::test]
    async fn a_union_without_events_opens_the_form_adding_one() {
        let probe = OpenProbe::default();
        let props = OpenHost {
            probe: probe.clone(),
            with_marriage: false,
        };
        let mut dom = VirtualDom::new_with_props(open_host, props);
        settle(&mut dom).await;
        assert_eq!(probe.0.borrow().last(), Some(&(None, true, None)));
    }

    fn child(link: u128, person: u128) -> FamilyChild {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(link),
            "family_id": Uuid::from_u128(99),
            "person_id": Uuid::from_u128(person),
            "child_type": "biological",
            "sort_order": 0,
        }))
        .unwrap()
    }

    /// A detachment is staged by person, but the endpoint deletes a
    /// family-child link: sending the person's id answered 404.
    #[test]
    fn a_detachment_deletes_the_childs_link_not_the_person() {
        let children = [child(1, 10), child(2, 20), child(3, 30)];
        let staged = HashSet::from([Uuid::from_u128(20), Uuid::from_u128(30)]);

        assert_eq!(
            links_to_detach(&children, &staged),
            [Uuid::from_u128(2), Uuid::from_u128(3)]
        );
        assert!(links_to_detach(&children, &HashSet::new()).is_empty());
    }
}
