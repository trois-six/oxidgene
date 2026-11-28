//! Downloading a media, and naming the file it is saved as.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MediaDownloadSource {
    File { tree_id: Uuid, media_id: Uuid },
    Archive { tree_id: Uuid, media_id: Uuid },
    Remote(String),
}

impl MediaDownloadSource {
    /// Availability depends on the file record, never on preview decoding.
    pub(super) fn for_media(tree_id: Uuid, media: &oxidgene_core::types::Media) -> Option<Self> {
        if media.is_document() {
            None
        } else if media.storage_key.is_some() {
            Some(Self::File {
                tree_id,
                media_id: media.id,
            })
        } else if oxidgene_core::types::is_remote_url(&media.file_path) {
            Some(Self::Remote(media.file_path.trim().to_string()))
        } else {
            None
        }
    }

    pub(super) fn path(&self) -> String {
        match self {
            Self::File { tree_id, media_id } => {
                format!("/api/v1/trees/{tree_id}/media/{media_id}/download")
            }
            Self::Archive { tree_id, media_id } => {
                format!("/api/v1/trees/{tree_id}/media/{media_id}/archive")
            }
            Self::Remote(url) => url.clone(),
        }
    }
}

/// Save downloads through the shared client without buffering them in the UI.
#[component]
pub(super) fn DownloadMediaButton(
    source: MediaDownloadSource,
    file_name: String,
    /// What the button says. Defaults to "Download file"; the archive button
    /// passes its own, since two identical buttons side by side would leave
    /// the reader guessing which is which. Ignored for a remote page, which is
    /// offered as a link and says so.
    label: Option<String>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    // Somebody else serves this page. Pulling it through here would make us a
    // proxy for their bandwidth and put the transfer at the mercy of a CORS
    // policy that is not ours to set, so the offer is the address itself — the
    // only thing we ever held about the file.
    if let MediaDownloadSource::Remote(url) = &source {
        return rsx! {
            a {
                class: "btn btn-outline media-download",
                href: "{url}",
                target: "_blank",
                rel: "noopener noreferrer",
                title: "{url}",
                {i18n.t("media.open_remote_link")}
            }
        };
    }

    let label = label.unwrap_or_else(|| i18n.t("media.download_file"));
    let icon = rsx! {
        svg {
            width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
            stroke: "currentColor", "strokeWidth": "2", "strokeLinecap": "round",
            "strokeLinejoin": "round", "aria-hidden": "true",
            path { d: "M12 3v12m-5-5 5 5 5-5M5 16v4h14v-4" }
        }
    };

    #[cfg(target_arch = "wasm32")]
    {
        let download = move |_| {
            let api = api.clone();
            let source = source.clone();
            let mut destination = crate::api::BrowserDownload::new(&file_name);
            busy.set(true);
            error.set(None);
            spawn(async move {
                match destination.ready().await {
                    Ok(true) => {
                        if api
                            .download_in_browser(destination, &source.path())
                            .await
                            .is_err()
                        {
                            error.set(Some(i18n.t("media.download_failed")));
                        }
                    }
                    Ok(false) => {}
                    Err(_) => error.set(Some(i18n.t("media.download_failed"))),
                }
                busy.set(false);
            });
        };
        rsx! {
            button {
                class: "btn btn-outline media-download",
                r#type: "button",
                disabled: busy(),
                onclick: download,
                aria_busy: busy(),
                {icon}
                if busy() { {i18n.t("media.downloading")} } else { {label} }
            }
            if let Some(err) = error() {
                div { class: "error-msg", role: "alert", "{err}" }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let save = move |_| {
            let api = api.clone();
            let source = source.clone();
            let file_name = file_name.clone();
            spawn(async move {
                busy.set(true);
                error.set(None);
                // Ask for the destination first: fetching several megabytes
                // and only then discovering the user cancelled is work thrown
                // away, and a dialog that opens after a delay reads as a hang.
                let target = rfd::AsyncFileDialog::new()
                    // The button says "Download"; the OS dialog it opens is a
                    // save dialog, and titling it as one is what the platform's
                    // own conventions expect.
                    .set_title(i18n.t("media.save_as"))
                    .set_file_name(&file_name)
                    .save_file()
                    .await;
                let Some(target) = target else {
                    busy.set(false);
                    return;
                };
                match api.download_to_file(&source.path(), target.path()).await {
                    Ok(()) => {}
                    Err(ApiError::Io(_)) => error.set(Some(i18n.t("media.save_failed"))),
                    Err(_) => error.set(Some(i18n.t("media.download_failed"))),
                }
                busy.set(false);
            });
        };

        rsx! {
            button {
                class: "btn btn-outline media-download",
                r#type: "button",
                disabled: busy(),
                onclick: save,
                aria_busy: busy(),
                {icon}
                if busy() { {i18n.t("media.downloading")} } else { {label} }
            }
            if let Some(err) = error() {
                div { class: "error-msg", role: "alert", "{err}" }
            }
        }
    }
}

/// A document's name with any extension trimmed, for naming its archive.
///
/// A document titled `Livret de famille` zips to `Livret de famille.zip`; one
/// an import called `deposit_4713.jpg` should not zip to
/// `deposit_4713.jpg.zip`.
pub(crate) fn archive_stem(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "document".to_string();
    }
    match trimmed.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 4
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            stem.to_string()
        }
        _ => trimmed.to_string(),
    }
}

/// The name a media should be saved under.
///
/// `file_name` is what the record calls the file and is the right answer when
/// it looks like a file name. It often is not: a Geneanet deposit is titled
/// "Mariage de Pierre E\u{2026}", and a browser handed that as a download name
/// saves a file the operating system will not open by double-click, because
/// nothing says it is a JPEG. Where the name carries no usable extension, the
/// MIME type supplies one.
pub(crate) fn download_name(file_name: &str, mime_type: &str) -> String {
    let trimmed = file_name.trim();
    let stem = if trimmed.is_empty() { "media" } else { trimmed };
    let has_extension = stem.rsplit_once('.').is_some_and(|(before, ext)| {
        !before.is_empty()
            && !ext.is_empty()
            && ext.len() <= 4
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    });
    if has_extension {
        return stem.to_string();
    }
    match extension_for_mime(mime_type) {
        Some(ext) => format!("{stem}.{ext}"),
        None => stem.to_string(),
    }
}

/// The conventional extension for a MIME type.
fn extension_for_mime(mime_type: &str) -> Option<&'static str> {
    Some(match mime_type.split(';').next()?.trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/tiff" => "tif",
        "image/webp" => "webp",
        "image/jxl" => "jxl",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        "application/pdf" => "pdf",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "audio/mpeg" => "mp3",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "text/plain" => "txt",
        _ => return None,
    })
}

/// A stored file size as a person reads it; a negative size, which the
/// column allows but no write produces, reads as empty.
pub(super) fn media_size(bytes: i64) -> String {
    crate::utils::human_size(u64::try_from(bytes).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_use_the_displayed_file_regardless_of_preview_support() {
        let tree_id = Uuid::from_u128(1);
        let media_id = Uuid::from_u128(2);
        let document_id = Uuid::from_u128(3);
        let mut media: oxidgene_core::types::Media = serde_json::from_value(serde_json::json!({
            "id": media_id,
            "tree_id": tree_id,
            "parent_media_id": document_id,
            "file_name": "sample",
            "file_path": "sample",
            "mime_type": "image/jpeg",
            "storage_key": "sample-key",
            "page_count": 1,
            "file_size": 42,
            "created_at": "2000-01-01T00:00:00Z",
            "updated_at": "2000-01-01T00:00:00Z"
        }))
        .unwrap();
        for mime in [
            "image/jpeg",
            "application/pdf",
            "video/mp4",
            "audio/mpeg",
            "application/octet-stream",
        ] {
            media.mime_type = mime.to_string();
            assert_eq!(
                MediaDownloadSource::for_media(tree_id, &media),
                Some(MediaDownloadSource::File { tree_id, media_id })
            );
        }
        media.storage_key = None;
        assert_eq!(MediaDownloadSource::for_media(tree_id, &media), None);
        media.file_path = "https://example.invalid/sample.pdf".to_string();
        assert_eq!(
            MediaDownloadSource::for_media(tree_id, &media),
            Some(MediaDownloadSource::Remote(media.file_path.clone()))
        );
        media.parent_media_id = None;
        assert_eq!(
            MediaDownloadSource::for_media(tree_id, &media),
            None,
            "document containers are not individual files"
        );
    }

    #[test]
    fn a_download_keeps_an_extension_it_already_has() {
        assert_eq!(download_name("scan.jpg", "image/jpeg"), "scan.jpg");
        assert_eq!(download_name("acte.PDF", "application/pdf"), "acte.PDF");
    }

    #[test]
    fn a_titled_deposit_is_given_the_extension_its_type_implies() {
        // What a Geneanet import produces: a caption, not a file name. Saved
        // as-is, the file will not open by double-click.
        assert_eq!(
            download_name("Mariage de Pierre", "image/jpeg"),
            "Mariage de Pierre.jpg"
        );
        assert_eq!(
            download_name("Livret de famille", "application/pdf"),
            "Livret de famille.pdf"
        );
    }

    #[test]
    fn a_full_stop_in_a_title_is_not_mistaken_for_an_extension() {
        assert_eq!(
            download_name("Acte n. 12 du registre", "image/jpeg"),
            "Acte n. 12 du registre.jpg"
        );
    }

    #[test]
    fn a_type_we_have_no_extension_for_leaves_the_name_alone() {
        assert_eq!(download_name("mystery", "application/x-thing"), "mystery");
        assert_eq!(download_name("", "application/x-thing"), "media");
    }

    #[test]
    fn an_archive_is_named_after_the_document_not_its_first_page() {
        assert_eq!(archive_stem("Livret de famille"), "Livret de famille");
        assert_eq!(archive_stem("deposit_4713.jpg"), "deposit_4713");
        assert_eq!(archive_stem("  "), "document");
    }
}
