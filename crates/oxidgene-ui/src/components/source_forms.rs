//! The source and repository editors, opened from the Dictionary: a source's
//! bibliographic fields with, behind "More details", its agency and the
//! repositories holding it; and a repository's name, address and contact
//! details. See `docs/ui-dictionary.md`.
//!
//! A source's repository links are their own writes, made the moment one is
//! added or removed — like an event's witnesses — while the fields above wait
//! for Save.

use dioxus::prelude::*;
use oxidgene_contract::note::{NewNote, NotePatch};
use oxidgene_contract::patch::Patch;
use oxidgene_contract::repository::{
    NewRepository, NewSourceRepository, RepositoryMerge, RepositoryPatch,
};
use oxidgene_contract::source::SourcePatch;
use oxidgene_core::SourceMediaType;
use oxidgene_core::types::{Repository, Source, SourceRepository};
use uuid::Uuid;

use crate::api::{ApiClient, ApiError};
use crate::components::merge_fields::{
    MergeCandidate, MergeField, MergeOffer, MergePicks, merged_value, same_name, use_merge_offer,
};
use crate::components::modal::Modal;
use crate::components::person_form::{DeleteSection, MoreDetails};
use crate::components::resource_view::{ResourceView, SkeletonShape};
use crate::components::text_field::{TextArea, TextInput};
use crate::i18n::{I18n, use_i18n};
use crate::ui_observability::use_ui_resource;
use crate::utils::opt_str;
use crate::writes::use_write_generations;

/// The value of the repository picker's "new repository" choice.
const NEW_REPOSITORY: &str = "new";

/// What a medium is called.
pub(crate) fn medium_label(i18n: &I18n, medium: SourceMediaType) -> String {
    i18n.t(&format!("media.medium.{}", medium.as_str()))
}

/// "Name — call number · medium": a link as a row reads it.
fn link_label(i18n: &I18n, name: &str, link: &SourceRepository) -> String {
    let detail = [
        link.call_number.clone(),
        link.media_type.map(|m| medium_label(i18n, m)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{00B7} ");
    if detail.is_empty() {
        name.to_string()
    } else {
        format!("{name} \u{2014} {detail}")
    }
}

/// The text of a field, `None` when blank.
fn field(text: &str) -> Option<String> {
    opt_str(text.trim())
}

/// What the source editor loads: the source, its links, and every
/// repository of the tree for the picker.
#[derive(Clone, PartialEq)]
struct SourceState {
    source: Source,
    links: Vec<SourceRepository>,
    repositories: Vec<Repository>,
}

async fn load_source_state(
    api: &ApiClient,
    tree_id: Uuid,
    source_id: Uuid,
) -> Result<SourceState, ApiError> {
    Ok(SourceState {
        source: api.get_source(tree_id, source_id).await?,
        links: api.source_repositories(tree_id, source_id).await?,
        repositories: api.list_all_repositories(tree_id).await?,
    })
}

/// Edits a source.
#[component]
pub fn SourceEditor(
    tree_id: Uuid,
    source_id: Uuid,
    on_close: EventHandler<()>,
    on_saved: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut title = use_signal(String::new);
    let mut author = use_signal(String::new);
    let mut publisher = use_signal(String::new);
    let mut abbreviation = use_signal(String::new);
    let mut agency = use_signal(String::new);
    let mut more = use_signal(|| false);
    let mut loaded = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let api_load = api.clone();
    // Read again after each write to the tree, its repositories' among them;
    // the fields are seeded once, so what the user typed stays.
    let writes = use_write_generations();
    let state = use_ui_resource("source_editor", move || {
        let api = api_load.clone();
        let _written = writes.tree(tree_id);
        async move { load_source_state(&api, tree_id, source_id).await }
    });

    use_effect(move || {
        let Some(Ok(loaded_state)) = &*state.read() else {
            return;
        };
        if *loaded.peek() {
            return;
        }
        let source = &loaded_state.source;
        title.set(source.title.clone());
        author.set(source.author.clone().unwrap_or_default());
        publisher.set(source.publisher.clone().unwrap_or_default());
        abbreviation.set(source.abbreviation.clone().unwrap_or_default());
        agency.set(source.agency.clone().unwrap_or_default());
        // Open from the start when it holds something.
        more.set(source.agency.is_some() || !loaded_state.links.is_empty());
        loaded.set(true);
    });

    let save = move |_| {
        let api = api.clone();
        let body = SourcePatch {
            title: Some(title().trim().to_string()),
            author: Patch::write(field(&author())),
            publisher: Patch::write(field(&publisher())),
            abbreviation: Patch::write(field(&abbreviation())),
            agency: Patch::write(field(&agency())),
        };
        if title().trim().is_empty() {
            error.set(Some(i18n.t("dictionary.source.title_required")));
            return;
        }
        saving.set(true);
        error.set(None);
        spawn(async move {
            match api.update_source(tree_id, source_id, &body).await {
                Ok(_) => {
                    crate::components::toast::success(i18n.t("toast.saved"));
                    on_saved.call(());
                }
                Err(e) => {
                    saving.set(false);
                    error.set(Some(e.message(&i18n)));
                }
            }
        });
    };

    let loaded_state = state.read().as_ref().and_then(|s| s.as_ref().ok()).cloned();
    rsx! {
        Modal {
            class: "dict-edit-modal is-wide",
            label: i18n.t("dictionary.source.title"),
            busy: saving(),
            on_close,
            div { class: "dict-edit-header",
                h2 { {i18n.t("dictionary.source.title")} }
                button { class: "person-form-close", onclick: move |_| on_close.call(()), "✕" }
            }
            match &loaded_state {
                None => ResourceView::section(SkeletonShape::Lines).pending(&i18n, state),
                Some(loaded_state) => rsx! {
                    div { class: "form-group",
                        label { {i18n.t("dictionary.source.field_title")} }
                        TextInput {
                            r#type: "text",
                            value: "{title}",
                            on_input: move |text: String| title.set(text),
                        }
                    }
                    div { class: "form-row",
                        div { class: "form-group",
                            label { {i18n.t("dictionary.source.author")} }
                            TextInput {
                                r#type: "text",
                                value: "{author}",
                                on_input: move |text: String| author.set(text),
                            }
                        }
                        div { class: "form-group",
                            label { {i18n.t("dictionary.source.abbreviation")} }
                            TextInput {
                                r#type: "text",
                                value: "{abbreviation}",
                                on_input: move |text: String| abbreviation.set(text),
                            }
                        }
                    }
                    div { class: "form-group",
                        label { {i18n.t("dictionary.source.publisher")} }
                        TextArea {
                            rows: 2,
                            value: "{publisher}",
                            on_input: move |text: String| publisher.set(text),
                        }
                    }
                    MoreDetails { open: more,
                        div { class: "form-group",
                            label { {i18n.t("person_form.agency")} }
                            TextInput {
                                r#type: "text",
                                value: "{agency}",
                                on_input: move |text: String| agency.set(text),
                            }
                        }
                        SourceRepositories {
                            tree_id,
                            source_id,
                            links: loaded_state.links.clone(),
                            repositories: loaded_state.repositories.clone(),
                        }
                    }
                },
            }
            if let Some(err) = error() {
                div { class: "error-msg", "{err}" }
            }
            div { class: "modal-actions",
                button { class: "td-btn", onclick: move |_| on_close.call(()), {i18n.t("common.cancel")} }
                button {
                    class: "td-btn td-btn-primary",
                    disabled: saving() || !loaded(),
                    onclick: save,
                    if saving() { {i18n.t("common.saving")} } else { {i18n.t("common.save")} }
                }
            }
        }
    }
}

/// The repositories holding a source: one row per link, removable, and a
/// row adding one — picking a repository of the tree or naming a new one.
#[component]
fn SourceRepositories(
    tree_id: Uuid,
    source_id: Uuid,
    links: Vec<SourceRepository>,
    repositories: Vec<Repository>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut choice = use_signal(String::new);
    let mut new_name = use_signal(String::new);
    let mut call_number = use_signal(String::new);
    let mut medium = use_signal(|| None::<SourceMediaType>);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let mut sorted = repositories.clone();
    sorted.sort_by_cached_key(|r| r.name.to_lowercase());
    let name_of = |id: Uuid| {
        repositories
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_default()
    };

    let api_add = api.clone();
    let add = move |_| {
        let api = api_add.clone();
        let picked = choice();
        let name = new_name().trim().to_string();
        let body_call = field(&call_number());
        let body_medium = medium();
        spawn(async move {
            busy.set(true);
            error.set(None);
            let result = add_link(
                &api,
                tree_id,
                source_id,
                &picked,
                &name,
                body_call,
                body_medium,
            )
            .await;
            busy.set(false);
            match result {
                Ok(()) => {
                    choice.set(String::new());
                    new_name.set(String::new());
                    call_number.set(String::new());
                    medium.set(None);
                }
                Err(e) => error.set(Some(e.message(&i18n))),
            }
        });
    };
    let can_add = !busy()
        && match choice().as_str() {
            "" => false,
            NEW_REPOSITORY => !new_name().trim().is_empty(),
            _ => true,
        };

    rsx! {
        div { class: "pf-ns-block",
            label { class: "pf-ns-label", {i18n.t("dictionary.source.repositories")} }
            if links.is_empty() {
                p { class: "pf-ns-hint", {i18n.t("dictionary.source.no_repositories")} }
            }
            for link in links.iter() {
                {
                    let link_id = link.id;
                    let label = link_label(&i18n, &name_of(link.repository_id), link);
                    let api = api.clone();
                    rsx! {
                        div { key: "{link_id}", class: "pf-witness-row",
                            span { class: "pf-witness-name", "{label}" }
                            button {
                                class: "pf-row-btn is-danger",
                                r#type: "button",
                                disabled: busy(),
                                onclick: move |_| {
                                    let api = api.clone();
                                    spawn(async move {
                                        busy.set(true);
                                        let result = api.remove_source_repository(tree_id, source_id, link_id).await;
                                        busy.set(false);
                                        if let Err(e) = result {
                                            error.set(Some(e.message(&i18n)));
                                        }
                                    });
                                },
                                {i18n.t("common.remove")}
                            }
                        }
                    }
                }
            }
            div { class: "pf-witness-add",
                div { class: "form-row",
                    div { class: "form-group",
                        label { {i18n.t("dictionary.source.repository")} }
                        select {
                            value: "{choice}",
                            oninput: move |e: Event<FormData>| choice.set(e.value()),
                            option { value: "", {i18n.t("dictionary.source.pick_repository")} }
                            for repository in sorted.iter() {
                                option { key: "{repository.id}", value: "{repository.id}", "{repository.name}" }
                            }
                            option { value: NEW_REPOSITORY, {i18n.t("dictionary.source.new_repository")} }
                        }
                    }
                    if choice() == NEW_REPOSITORY {
                        div { class: "form-group",
                            label { {i18n.t("dictionary.repository.name")} }
                            TextInput {
                                r#type: "text",
                                value: "{new_name}",
                                on_input: move |text: String| new_name.set(text),
                            }
                        }
                    }
                }
                div { class: "form-row",
                    div { class: "form-group",
                        label { {i18n.t("dictionary.source.call_number")} }
                        TextInput {
                            r#type: "text",
                            value: "{call_number}",
                            on_input: move |text: String| call_number.set(text),
                        }
                    }
                    div { class: "form-group",
                        label { {i18n.t("dictionary.source.medium")} }
                        select {
                            onchange: move |e: Event<FormData>| medium.set(SourceMediaType::parse(&e.value())),
                            option { value: "", selected: medium().is_none(), "\u{2014}" }
                            for m in SourceMediaType::all() {
                                option {
                                    key: "{m.as_str()}",
                                    value: "{m.as_str()}",
                                    selected: medium() == Some(*m),
                                    {medium_label(&i18n, *m)}
                                }
                            }
                        }
                    }
                }
                if let Some(err) = error() {
                    div { class: "error-msg", "{err}" }
                }
                button {
                    class: "pf-add-btn",
                    r#type: "button",
                    disabled: !can_add,
                    onclick: add,
                    {i18n.t("dictionary.source.add_repository")}
                }
            }
        }
    }
}

/// Links source `source_id` to the repository `picked` names — creating a
/// repository called `name` for the "new repository" choice.
async fn add_link(
    api: &ApiClient,
    tree_id: Uuid,
    source_id: Uuid,
    picked: &str,
    name: &str,
    call_number: Option<String>,
    media_type: Option<SourceMediaType>,
) -> Result<(), ApiError> {
    let repository_id = match picked.parse::<Uuid>() {
        Ok(id) => id,
        Err(_) => {
            api.create_repository(
                tree_id,
                &NewRepository {
                    name: name.to_string(),
                    ..Default::default()
                },
            )
            .await?
            .id
        }
    };
    api.add_source_repository(
        tree_id,
        source_id,
        &NewSourceRepository {
            repository_id: repository_id.into(),
            call_number,
            media_type,
            sort_order: None,
        },
    )
    .await
    .map(|_| ())
}

/// A repository as its editor holds it, with its first note.
#[derive(Clone, PartialEq, Default)]
struct RepositoryState {
    repository: Option<Repository>,
    note_id: Option<Uuid>,
    note: String,
}

async fn load_repository_state(
    api: &ApiClient,
    tree_id: Uuid,
    repository: Option<Repository>,
) -> Result<RepositoryState, ApiError> {
    let Some(repository) = repository else {
        return Ok(RepositoryState::default());
    };
    let note = api
        .list_repository_notes(tree_id, repository.id)
        .await?
        .into_iter()
        .next();
    Ok(RepositoryState {
        note_id: note.as_ref().map(|n| n.id),
        note: note.map(|n| n.text).unwrap_or_default(),
        repository: Some(repository),
    })
}

/// The fields of the repository editor.
#[derive(Clone)]
struct RepositoryFields {
    name: String,
    address: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    website: Option<String>,
    note: String,
}

/// Writes `fields` — creating the repository when `state` holds none — and
/// reconciles its first note.
async fn save_repository(
    api: &ApiClient,
    tree_id: Uuid,
    state: &RepositoryState,
    fields: RepositoryFields,
) -> Result<(), ApiError> {
    let note = fields.note.clone();
    let saved = match &state.repository {
        Some(repository) => {
            api.update_repository(
                tree_id,
                repository.id,
                &RepositoryPatch {
                    name: Some(fields.name),
                    address: Patch::write(fields.address),
                    phone: Patch::write(fields.phone),
                    email: Patch::write(fields.email),
                    website: Patch::write(fields.website),
                },
            )
            .await?
        }
        None => {
            api.create_repository(
                tree_id,
                &NewRepository {
                    name: fields.name,
                    address: fields.address,
                    phone: fields.phone,
                    email: fields.email,
                    website: fields.website,
                },
            )
            .await?
        }
    };
    save_note(api, tree_id, state, saved.id, &note).await
}

/// Saves the editor: writes `fields`, or with `merge` folds the edited
/// repository into another. Its note is its own: saved first, it moves with
/// the others into the repository kept.
async fn save_or_merge(
    api: &ApiClient,
    tree_id: Uuid,
    state: &RepositoryState,
    fields: RepositoryFields,
    merge: Option<RepositoryMerge>,
) -> Result<(), ApiError> {
    match (merge, &state.repository) {
        (Some(body), Some(this)) => {
            save_note(api, tree_id, state, this.id, &fields.note).await?;
            api.merge_repository(tree_id, this.id, &body).await?;
            Ok(())
        }
        _ => save_repository(api, tree_id, state, fields).await,
    }
}

/// Reconciles the first note of repository `repository_id` with `note`:
/// written, changed or deleted as the editor left it.
async fn save_note(
    api: &ApiClient,
    tree_id: Uuid,
    state: &RepositoryState,
    repository_id: Uuid,
    note: &str,
) -> Result<(), ApiError> {
    let note = note.trim();
    match (state.note_id, note.is_empty()) {
        (Some(id), true) => api.delete_note(tree_id, id).await?,
        (Some(id), false) if note != state.note.trim() => {
            api.update_note(
                tree_id,
                id,
                &NotePatch {
                    text: Some(note.to_string()),
                    ..NotePatch::default()
                },
            )
            .await?;
        }
        (None, false) => {
            api.create_note(
                tree_id,
                &NewNote {
                    text: note.to_string(),
                    person_id: None,
                    event_id: None,
                    family_id: None,
                    source_id: None,
                    media_id: None,
                    repository_id: Some(repository_id.into()),
                    confidential: false,
                },
            )
            .await?;
        }
        _ => {}
    }
    Ok(())
}

/// The repositories of `others` other than `this` whose name matches
/// `name`, as merge candidates named with the first line of their address,
/// which tells two of one name apart. A new repository merges into none.
fn repository_candidates(
    this: Option<&Repository>,
    others: &[Repository],
    name: &str,
) -> Vec<MergeCandidate> {
    let Some(this) = this else {
        return Vec::new();
    };
    others
        .iter()
        .filter(|other| other.id != this.id && same_name(&other.name, name))
        .map(|other| {
            let line = other
                .address
                .as_deref()
                .and_then(|a| a.lines().map(str::trim).find(|l| !l.is_empty()));
            MergeCandidate {
                id: other.id,
                name: other.name.clone(),
                option: match line {
                    Some(line) => format!("{} \u{2014} {line}", other.name),
                    None => other.name.clone(),
                },
            }
        })
        .collect()
}

/// The fields a repository merge compares, the edited repository's as typed
/// in `edited` (name, address, phone, email, website).
fn repository_fields(i18n: I18n, edited: [String; 5], target: &Repository) -> Vec<MergeField> {
    let theirs = [
        Some(target.name.clone()),
        target.address.clone(),
        target.phone.clone(),
        target.email.clone(),
        target.website.clone(),
    ];
    [
        ("name", "dictionary.repository.name"),
        ("address", "dictionary.repository.address"),
        ("phone", "dictionary.repository.phone"),
        ("email", "dictionary.repository.email"),
        ("website", "dictionary.repository.website"),
    ]
    .into_iter()
    .zip(edited.into_iter().zip(theirs))
    .map(|((key, label), (edited, theirs))| MergeField {
        key,
        label: i18n.t(label),
        values: [edited.trim().to_string(), theirs.unwrap_or_default()],
    })
    .collect()
}

/// The merge an edit of a repository makes, when its name matches another
/// repository's and the user keeps the merge: the repository merged into,
/// and the fields chosen from either.
fn repository_merge(
    target: &Repository,
    fields: &[MergeField],
    picks: &MergePicks,
) -> RepositoryMerge {
    let value = |key: &str| {
        fields
            .iter()
            .find(|field| field.key == key)
            .map(|field| merged_value(field, picks))
            .filter(|value| !value.is_empty())
    };
    RepositoryMerge {
        into: target.id.into(),
        name: value("name").unwrap_or_else(|| target.name.clone()),
        address: value("address"),
        phone: value("phone"),
        email: value("email"),
        website: value("website"),
    }
}

/// Creates a repository (`repository` absent) or edits one. An edited
/// repository whose name matches another of `others` can merge into it,
/// choosing field by field what the merged repository keeps
/// (`docs/ui-dictionary.md` §19).
#[component]
pub fn RepositoryEditor(
    tree_id: Uuid,
    repository: Option<Repository>,
    /// The tree's other repositories, to find the one a name matches.
    #[props(default)]
    others: Vec<Repository>,
    on_close: EventHandler<()>,
    on_saved: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let seed = repository.clone();
    let mut name = use_signal(|| seed.as_ref().map(|r| r.name.clone()).unwrap_or_default());
    let mut address = use_signal(|| {
        seed.as_ref()
            .and_then(|r| r.address.clone())
            .unwrap_or_default()
    });
    let mut phone = use_signal(|| {
        seed.as_ref()
            .and_then(|r| r.phone.clone())
            .unwrap_or_default()
    });
    let mut email = use_signal(|| {
        seed.as_ref()
            .and_then(|r| r.email.clone())
            .unwrap_or_default()
    });
    let mut website = use_signal(|| {
        seed.as_ref()
            .and_then(|r| r.website.clone())
            .unwrap_or_default()
    });
    let mut note = use_signal(String::new);
    let mut note_loaded = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let offer = use_merge_offer();
    let candidates = repository_candidates(repository.as_ref(), &others, &name());
    let target: Option<Repository> = offer
        .target(&candidates)
        .and_then(|candidate| others.iter().find(|r| r.id == candidate.id))
        .cloned();
    let renamed = repository.as_ref().map(|r| r.name.trim()) != Some(name().trim());
    let merging = offer.merging(target.is_some(), renamed);
    let merge_fields = target
        .as_ref()
        .map(|target| {
            repository_fields(
                i18n,
                [name(), address(), phone(), email(), website()],
                target,
            )
        })
        .unwrap_or_default();

    let api_load = api.clone();
    let loading = repository.clone();
    let state = use_ui_resource("repository_editor", move || {
        let api = api_load.clone();
        let repository = loading.clone();
        async move { load_repository_state(&api, tree_id, repository).await }
    });
    use_effect(move || {
        if let Some(Ok(loaded)) = &*state.read()
            && !*note_loaded.peek()
        {
            note.set(loaded.note.clone());
            note_loaded.set(true);
        }
    });

    let merge = target
        .as_ref()
        .filter(|_| merging)
        .map(|target| repository_merge(target, &merge_fields, &offer.picks.read()));
    let api_save = api.clone();
    let save = move |_| {
        let api = api_save.clone();
        let current = match &*state.read() {
            Some(Ok(current)) => current.clone(),
            _ => return,
        };
        if name().trim().is_empty() {
            error.set(Some(i18n.t("dictionary.repository.name_required")));
            return;
        }
        let fields = RepositoryFields {
            name: name().trim().to_string(),
            address: field(&address()),
            phone: field(&phone()),
            email: field(&email()),
            website: field(&website()),
            note: note(),
        };
        let merge = merge.clone();
        saving.set(true);
        error.set(None);
        spawn(async move {
            match save_or_merge(&api, tree_id, &current, fields, merge).await {
                Ok(()) => {
                    crate::components::toast::success(i18n.t("toast.saved"));
                    on_saved.call(());
                }
                Err(e) => {
                    saving.set(false);
                    error.set(Some(e.message(&i18n)));
                }
            }
        });
    };

    let api_delete = api.clone();
    let existing_id = repository.as_ref().map(|r| r.id);
    let title_key = if existing_id.is_some() {
        "dictionary.repository.edit_title"
    } else {
        "dictionary.repository.new_title"
    };
    let repository_name = repository
        .as_ref()
        .map(|r| r.name.clone())
        .unwrap_or_default();
    rsx! {
        Modal {
            class: "dict-edit-modal",
            label: i18n.t(title_key),
            busy: saving(),
            on_close,
            div { class: "dict-edit-header",
                h2 { {i18n.t(title_key)} }
                button { class: "person-form-close", onclick: move |_| on_close.call(()), "✕" }
            }
            div { class: "form-group",
                label { {i18n.t("dictionary.repository.name")} }
                TextInput {
                    r#type: "text",
                    value: "{name}",
                    on_input: move |text: String| {
                        name.set(text);
                        offer.reset();
                    },
                }
            }
            div { class: "form-group",
                label { {i18n.t("dictionary.repository.address")} }
                TextArea {
                    rows: 3,
                    value: "{address}",
                    on_input: move |text: String| address.set(text),
                }
            }
            div { class: "form-row",
                div { class: "form-group",
                    label { {i18n.t("dictionary.repository.phone")} }
                    TextInput {
                        r#type: "tel",
                        value: "{phone}",
                        on_input: move |text: String| phone.set(text),
                    }
                }
                div { class: "form-group",
                    label { {i18n.t("dictionary.repository.email")} }
                    TextInput {
                        r#type: "email",
                        value: "{email}",
                        on_input: move |text: String| email.set(text),
                    }
                }
            }
            div { class: "form-group",
                label { {i18n.t("dictionary.repository.website")} }
                TextInput {
                    r#type: "url",
                    value: "{website}",
                    on_input: move |text: String| website.set(text),
                }
            }
            div { class: "form-group",
                label { {i18n.t("person_form.notes")} }
                TextArea {
                    rows: 3,
                    value: "{note}",
                    on_input: move |text: String| note.set(text),
                }
            }
            if let Some(target) = &target {
                MergeOffer {
                    state: offer,
                    warning: i18n.t_args("dictionary.repository.exists", &[("name", &target.name)]),
                    candidates,
                    merging,
                    fields: merge_fields.clone(),
                }
            }
            if let Some(err) = error() {
                div { class: "error-msg", "{err}" }
            }
            div { class: "modal-actions",
                button { class: "td-btn", onclick: move |_| on_close.call(()), {i18n.t("common.cancel")} }
                button {
                    class: "td-btn td-btn-primary",
                    disabled: saving() || !note_loaded(),
                    onclick: save,
                    if saving() {
                        {i18n.t("common.saving")}
                    } else if merging {
                        {i18n.t("dictionary.merge.apply")}
                    } else {
                        {i18n.t("common.save")}
                    }
                }
            }
            if let Some(id) = existing_id {
                DeleteSection {
                    button_label: i18n.t("dictionary.repository.delete"),
                    title: repository_name.clone(),
                    message: i18n.t("dictionary.repository.delete_message"),
                    confirm_label: i18n.t("common.delete"),
                    busy_label: i18n.t("common.deleting"),
                    deleting: saving(),
                    error: None,
                    on_confirm: move |()| {
                        let api = api_delete.clone();
                        saving.set(true);
                        spawn(async move {
                            match api.delete_repository(tree_id, id).await {
                                Ok(()) => {
                                    crate::components::toast::success(i18n.t("toast.deleted"));
                                    on_saved.call(());
                                }
                                Err(e) => {
                                    saving.set(false);
                                    error.set(Some(e.message(&i18n)));
                                }
                            }
                        });
                    },
                }
            }
        }
    }
}
