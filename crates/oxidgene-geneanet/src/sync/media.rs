//! The writes of the media API on `www.geneanet.org` (docs/geneanet-sync.md
//! §10.3), as the website sends them: a deposit and its files, a reference
//! and its box, a page's transcript. The window sends each
//! ([`crate::script::ipc_media_at`]).

use oxidgene_core::enums::DocumentCategory;
use serde::{Deserialize, Serialize};

use crate::model::FacePosition;

/// The media API's path, the only one a [`MediaCall`] may name.
pub const API: &str = "/media/api/";

/// One write, ready for the window: its address, relative to
/// `https://www.geneanet.org`, and its form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaCall {
    pub url: String,
    pub form: MediaForm,
}

/// What a write sends, the JSON the window builds its request from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaForm {
    pub method: String,
    pub fields: Vec<(String, String)>,
    /// Files make the form a multipart one.
    pub files: Vec<MediaFile>,
}

/// A file of a deposit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFile {
    pub field: String,
    pub name: String,
    pub mime: String,
    /// The bytes, base64-encoded.
    pub data: String,
}

/// Who a reference names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Referenced<'a> {
    pub first_name: &'a str,
    pub surname: &'a str,
    /// The person's GeneWeb key, `n|p|oc`.
    pub key: &'a str,
    /// Whether Geneanet may show the person to anyone.
    pub public: bool,
}

/// What Geneanet answers to an upload.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Deposited {
    pub id: i64,
    #[serde(default)]
    pub private: bool,
    pub views: Vec<DepositedView>,
}

/// A page of a deposit just made.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DepositedView {
    pub id: i64,
    pub page: i64,
}

/// What Geneanet answers to a new reference.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NewReference {
    pub id: i64,
}

/// Why Geneanet refused a write, as its answer's `body` says it: the texts
/// of its JSON's `message` and `errors`, however nested. `None` for a body
/// that is no such JSON, a page of HTML for one.
#[must_use]
pub fn refusal(body: &str) -> Option<String> {
    fn texts(value: &serde_json::Value, said: bool, out: &mut Vec<String>) {
        match value {
            serde_json::Value::String(text) if said && !text.trim().is_empty() => {
                let text = text.trim().to_owned();
                if !out.contains(&text) {
                    out.push(text);
                }
            }
            serde_json::Value::Array(values) => {
                values.iter().for_each(|value| texts(value, said, out));
            }
            serde_json::Value::Object(fields) => {
                for (name, value) in fields {
                    let said = said || matches!(name.as_str(), "message" | "error" | "errors");
                    texts(value, said, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    texts(&serde_json::from_str(body).ok()?, false, &mut out);
    let text: String = out.join(" ; ").chars().take(300).collect();
    (!text.is_empty()).then_some(text)
}

fn call(method: &str, path: &str, fields: Vec<(String, String)>) -> MediaCall {
    MediaCall {
        url: format!("{API}deposits{path}"),
        form: MediaForm {
            method: method.to_owned(),
            fields,
            files: Vec::new(),
        },
    }
}

fn field(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_owned(), value.into())
}

/// A box in the whole percentages Geneanet keeps.
#[must_use]
pub fn whole(face: &FacePosition) -> FacePosition {
    let round = |value: f64| value.round().clamp(0.0, 100.0);
    let (x1, y1) = (round(face.x1).min(99.0), round(face.y1).min(99.0));
    FacePosition {
        x1,
        y1,
        x2: round(face.x2).max(x1 + 1.0),
        y2: round(face.y2).max(y1 + 1.0),
    }
}

fn box_fields(face: &FacePosition) -> Vec<(String, String)> {
    let face = whole(face);
    let side = |name: &str, value: f64| {
        field(
            &format!("reference[face][position][{name}]"),
            format!("{value:.0}"),
        )
    };
    vec![
        side("x1", face.x1),
        side("y1", face.y1),
        side("x2", face.x2),
        side("y2", face.y2),
        field("reference[face][image]", "regenerate"),
    ]
}

/// The longest title sent. Geneanet refuses a longer one, without telling
/// its limit: 81 characters are refused, and 70 are the longest seen there.
const TITLE_MAX: usize = 70;

/// `title` as Geneanet takes it. A longer one loses its middle, cut between
/// words: the end of an act's title is what finds the act again, its number
/// and view.
#[must_use]
pub fn short_title(title: &str) -> String {
    let title = title.trim();
    if title.chars().count() <= TITLE_MAX {
        return title.to_owned();
    }
    let loose = |c: char| c.is_whitespace() || matches!(c, '-' | ',' | ';' | '–');
    let kept = TITLE_MAX - " … ".chars().count();
    // One more than kept: a cut that falls between two words keeps both.
    let start: String = title.chars().take(kept * 2 / 5 + 1).collect();
    let start = start
        .rsplit_once(char::is_whitespace)
        .map_or("", |(whole, _)| whole.trim_end_matches(loose));
    // The end takes what the start leaves.
    let tail = kept - start.chars().count();
    let end: String = title
        .chars()
        .skip(title.chars().count() - tail - 1)
        .collect();
    let end = match end.split_once(char::is_whitespace) {
        Some((_, whole)) => whole.to_owned(),
        None => end.chars().skip(1).collect(),
    };
    format!("{start} … {}", end.trim_start_matches(loose))
        .trim()
        .to_owned()
}

/// Geneanet's type for a document of `category`, as the list of its media
/// manager names it. It has none for the parish registers, which go with the
/// civil registration that followed them.
#[must_use]
pub const fn deposit_type(category: Option<DocumentCategory>) -> &'static str {
    match category {
        Some(DocumentCategory::Portrait) => "portraits",
        Some(DocumentCategory::GroupPhoto) => "photo_groupe",
        Some(DocumentCategory::FamilyDocument) => "archive_familiale",
        Some(DocumentCategory::CivilRecord | DocumentCategory::ParishRecord) => "etat_civil",
        Some(DocumentCategory::NotarialArchive) => "doc_notarial",
        Some(DocumentCategory::MilitaryArchive) => "doc_militaire",
        Some(DocumentCategory::Census) => "recensement",
        Some(DocumentCategory::CoatOfArms) => "blasons",
        Some(DocumentCategory::Grave) => "tombes",
        Some(DocumentCategory::Other) | None => "autres",
    }
}

/// A new deposit of `files`, one page each, private from its upload.
#[must_use]
pub fn upload(
    title: &str,
    category: Option<DocumentCategory>,
    files: Vec<(String, String, String)>,
) -> MediaCall {
    let mut call = call(
        "POST",
        "",
        vec![
            field("deposit[type]", deposit_type(category)),
            field("deposit[private]", "1"),
            field("deposit[title]", short_title(title)),
        ],
    );
    call.form.files = files
        .into_iter()
        .enumerate()
        .map(|(page, (name, mime, data))| MediaFile {
            field: format!("deposit[views][{page}][uploadedFile]"),
            name,
            mime,
            data,
        })
        .collect();
    call
}

/// Makes a deposit private.
#[must_use]
pub fn make_private(deposit: i64, title: &str, category: Option<DocumentCategory>) -> MediaCall {
    call(
        "PUT",
        &format!("/{deposit}"),
        vec![
            field("deposit[title]", short_title(title)),
            field("deposit[type]", deposit_type(category)),
            field("deposit[private]", "1"),
        ],
    )
}

/// Deletes a deposit, its references with it.
#[must_use]
pub fn delete_deposit(deposit: i64) -> MediaCall {
    call("DELETE", &format!("/{deposit}"), Vec::new())
}

/// Names a person on a page, boxed when `face` is given.
#[must_use]
pub fn link(
    deposit: i64,
    view: i64,
    person: &Referenced<'_>,
    face: Option<&FacePosition>,
) -> MediaCall {
    let mut fields = vec![
        field("reference[firstname]", person.first_name),
        field("reference[lastname]", person.surname),
        field("reference[geneweb][ref]", person.key),
        field(
            "reference[geneweb][public]",
            if person.public { "1" } else { "0" },
        ),
    ];
    fields.extend(face.map(box_fields).unwrap_or_default());
    call(
        "POST",
        &format!("/{deposit}/views/{view}/references"),
        fields,
    )
}

/// Boxes a reference that has no box: Geneanet keeps the box of one that
/// has, which [`clear_box`] removes first.
#[must_use]
pub fn set_box(deposit: i64, view: i64, reference: i64, face: &FacePosition) -> MediaCall {
    call(
        "PATCH",
        &format!("/{deposit}/views/{view}/references/{reference}"),
        box_fields(face),
    )
}

/// Removes the box of a reference.
#[must_use]
pub fn clear_box(deposit: i64, view: i64, reference: i64) -> MediaCall {
    call(
        "PATCH",
        &format!("/{deposit}/views/{view}/references/{reference}"),
        vec![field("reference[face]", "")],
    )
}

/// Removes a reference.
#[must_use]
pub fn unlink(deposit: i64, view: i64, reference: i64) -> MediaCall {
    call(
        "DELETE",
        &format!("/{deposit}/views/{view}/references/{reference}"),
        Vec::new(),
    )
}

/// Writes a page's transcript; an empty one clears it.
#[must_use]
pub fn transcript(deposit: i64, view: i64, text: &str) -> MediaCall {
    call(
        "POST",
        &format!("/{deposit}/views/{view}/transcripts"),
        vec![field("transcript[content]", text)],
    )
}
