//! Where media bytes live.
//!
//! [`MediaStore`] is the seam between the API and whatever durably holds media
//! bytes. [`FsStore`] writes to a directory tree on local disk and `S3Store`
//! uses an S3-compatible bucket when the `s3` feature is enabled.
//!
//! # Content addressing
//!
//! A file's key is derived from the SHA-256 of its bytes, not from its name:
//!
//! ```text
//! {tree_id}/{first 2 hex}/{next 2 hex}/{full 64 hex}.{ext}
//! ```
//!
//! Three properties fall out of that, and all three are things genealogy
//! imports need. Uploading the same scan twice writes one file, which matters
//! when a census page documents eight siblings and arrives once per person.
//! The digest is a free, exact `ETag`, so a browser that has the file never
//! asks for the bytes again. And a corrupted transfer cannot masquerade as the
//! original, because the name would no longer match the content.
//!
//! Keys are scoped per tree rather than global. Deduplication stops at the
//! tree boundary — two trees holding the same photo store it twice — which is
//! the price of being able to delete a tree by removing one directory, with no
//! reference counting and no chance of a purge pulling a file out from under
//! another tree.
//!
//! # Crops
//!
//! The pictures cut out of a page for its vignettes are derived objects,
//! stored under the tree's prefix too, beside the originals they are cut
//! from (`docs/architecture.md` §4.2):
//!
//! ```text
//! {tree_id}/crops/{vignette_id}/{fingerprint}-{card|thumbnail}.jpg
//! ```
//!
//! A tree's purge takes them with its directory; a vignette's go with its
//! own directory, [`MediaStore::delete_crops`].

use std::path::{Path, PathBuf};
use std::pin::Pin;

use axum::body::Bytes;
use futures_util::Stream;
#[cfg(feature = "s3")]
use futures_util::{StreamExt, TryStreamExt};
#[cfg(feature = "s3")]
use object_store::aws::AmazonS3Builder;
#[cfg(feature = "s3")]
use object_store::{ObjectStore, ObjectStoreExt, WriteMultipart};
use oxidgene_core::error::OxidGeneError;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
#[cfg(feature = "s3")]
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// The outcome of writing bytes to a [`MediaStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    /// Store-relative key — what goes in `media.storage_key`.
    pub key: String,
    /// Lowercase hex SHA-256 of the content.
    pub sha256: String,
    /// Byte length of the content.
    pub size: i64,
    /// `true` if an identical file was already present and nothing was written.
    pub deduplicated: bool,
}

/// A stored crop, as [`MediaStore::crop_objects`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCrop {
    /// Its crop key.
    pub key: String,
    /// The vignette it was cut for.
    pub vignette_id: Uuid,
    /// Byte length of the object.
    pub size: u64,
}

pub type BlobStream = Pin<Box<dyn Stream<Item = Result<Bytes, OxidGeneError>> + Send + 'static>>;

/// A content-addressed blob store for media files.
#[async_trait::async_trait]
pub trait MediaStore: Send + Sync + std::fmt::Debug {
    /// Write `bytes` under `tree_id` and return the key they landed on.
    ///
    /// `extension` is the lowercase extension to hang off the key (no dot),
    /// used so a file served straight off disk keeps a recognisable name. It
    /// does not affect addressing: the same bytes stored under two different
    /// extensions are two entries.
    ///
    /// `bytes` is shared, not copied: a store that hands them on, as S3's
    /// request payload does, keeps a reference rather than a second buffer.
    async fn put(
        &self,
        tree_id: Uuid,
        extension: &str,
        bytes: Bytes,
    ) -> Result<StoredObject, OxidGeneError> {
        let sha256 = sha256_hex(&bytes);
        let key = key_for(tree_id, &sha256, extension);
        self.put_content(&key, sha256, bytes).await
    }

    /// Write a picture derived from a stored file — a thumbnail, a card —
    /// as [`Self::put`] writes a file. Kept apart so that a store counting
    /// what a tree holds counts its files, not what is made from them.
    async fn put_rendition(
        &self,
        tree_id: Uuid,
        extension: &str,
        bytes: Bytes,
    ) -> Result<StoredObject, OxidGeneError> {
        self.put(tree_id, extension, bytes).await
    }

    /// Write `bytes`, whose SHA-256 is `sha256`, at their content key `key`
    /// (`{tree_id}/{aa}/{bb}/{digest}.{ext}`), unless an object is there already.
    async fn put_content(
        &self,
        key: &str,
        sha256: String,
        bytes: Bytes,
    ) -> Result<StoredObject, OxidGeneError>;

    /// Write the file at `path` as [`Self::put`] writes bytes, without
    /// holding it in memory: under `tree_id`, at the content key its digest
    /// gives.
    async fn put_from_file(
        &self,
        tree_id: Uuid,
        extension: &str,
        path: &Path,
    ) -> Result<StoredObject, OxidGeneError> {
        let (sha256, size) = file_digest(path).await?;
        let key = key_for(tree_id, &sha256, extension);
        self.put_content_file(&key, sha256, size, path).await
    }

    /// Write the file at `path`, `size` bytes whose SHA-256 is `sha256`, at
    /// its content key `key` as [`Self::put_content`] writes bytes, unless an
    /// object is there already, without holding it in memory.
    async fn put_content_file(
        &self,
        key: &str,
        sha256: String,
        size: i64,
        path: &Path,
    ) -> Result<StoredObject, OxidGeneError>;

    /// Write `bytes` at job key `key`, replacing whatever is there.
    async fn put_job_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError>;

    /// Write `bytes` at the user-scoped key `key` (`users/{user_id}/…`, an
    /// avatar), outside every tree, replacing whatever is there.
    #[cfg(feature = "auth")]
    async fn put_user_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError>;

    /// The keys stored under `jobs/{job_id}/`.
    async fn job_keys(&self, job_id: Uuid) -> Result<Vec<String>, OxidGeneError>;

    /// Read back the bytes at `key`.
    async fn get(&self, key: &str) -> Result<Vec<u8>, OxidGeneError>;

    /// Copy a local file into a job-owned key without materializing it in memory.
    async fn put_file(&self, key: &str, path: &Path) -> Result<StoredObject, OxidGeneError>;

    /// Copy one stored job object to a local file without materializing it in memory.
    async fn get_to_file(&self, key: &str, path: &Path) -> Result<(), OxidGeneError>;

    /// Stream an object without materializing it in memory.
    async fn get_stream(&self, key: &str) -> Result<BlobStream, OxidGeneError>;

    /// Whether `key` currently resolves to a stored object.
    async fn exists(&self, key: &str) -> bool;

    /// Remove the object at `key`. Removing a missing key is not an error.
    async fn delete(&self, key: &str) -> Result<(), OxidGeneError>;

    /// Remove everything stored for `tree_id`. Used by the purge worker.
    async fn delete_tree(&self, tree_id: Uuid) -> Result<(), OxidGeneError>;

    /// Remove everything stored for job `job_id` — its inputs and its
    /// artifact, under `jobs/{job_id}/`. Removing nothing is not an error.
    async fn delete_job(&self, job_id: Uuid) -> Result<(), OxidGeneError>;

    /// The jobs that have anything stored under `jobs/`.
    async fn job_ids(&self) -> Result<Vec<Uuid>, OxidGeneError>;

    /// Write the crop `bytes` at crop key `key` (see [`crop_key`]),
    /// replacing whatever is there: the same key always holds the same
    /// picture, so a second writer changes nothing.
    async fn put_crop(&self, key: &str, bytes: Bytes) -> Result<(), OxidGeneError>;

    /// The crops stored for tree `tree_id`.
    async fn crop_objects(&self, tree_id: Uuid) -> Result<Vec<StoredCrop>, OxidGeneError>;

    /// Remove the crops stored for tree `tree_id`: those of vignette
    /// `vignette_id`, or every one of the tree's when `None`. Removing
    /// nothing is not an error.
    async fn delete_crops(
        &self,
        tree_id: Uuid,
        vignette_id: Option<Uuid>,
    ) -> Result<(), OxidGeneError>;

    /// The trees that have anything stored under their prefix.
    async fn tree_ids(&self) -> Result<Vec<Uuid>, OxidGeneError>;
}

/// The segment under a tree's prefix holding its crops.
const CROPS: &str = "crops";

/// The sizes a crop is stored at, as its key names them.
pub const CROP_SIZES: [&str; 2] = ["card", "thumbnail"];

/// The key of the crop of vignette `vignette_id` of tree `tree_id` whose
/// fingerprint is `fingerprint` (a lowercase hex SHA-256), at `size`, one
/// of [`CROP_SIZES`].
pub fn crop_key(tree_id: Uuid, vignette_id: Uuid, fingerprint: &str, size: &str) -> String {
    format!("{tree_id}/{CROPS}/{vignette_id}/{fingerprint}-{size}.jpg")
}

/// The tree and the vignette of crop key `key`; `None` for any other key.
pub fn crop_key_owner(key: &str) -> Option<(Uuid, Uuid)> {
    if crop_key_error(key).is_some() {
        return None;
    }
    let mut parts = key.split('/');
    let tree = parts.next()?.parse().ok()?;
    let vignette = parts.nth(1)?.parse().ok()?;
    Some((tree, vignette))
}

/// What is wrong with a crop key,
/// `{tree}/crops/{vignette}/{fingerprint}-{size}.jpg`, if anything.
fn crop_key_error(key: &str) -> Option<&'static str> {
    let mut parts = key.split('/');
    let (Some(tree), Some(CROPS), Some(vignette), Some(file), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Some("expected {tree}/crops/{vignette}/{fingerprint}-{size}.jpg");
    };
    if Uuid::parse_str(tree).is_err() || Uuid::parse_str(vignette).is_err() {
        return Some("tree and vignette segments must be UUIDs");
    }
    let Some((fingerprint, size)) = file
        .strip_suffix(".jpg")
        .and_then(|stem| stem.split_once('-'))
    else {
        return Some("invalid crop file name");
    };
    let hex = fingerprint.len() == 64
        && fingerprint
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    (!hex || !CROP_SIZES.contains(&size)).then_some("invalid crop file name")
}

/// Refuse anything but a crop key where only a crop may be written.
fn require_crop_key(key: &str) -> Result<(), OxidGeneError> {
    match crop_key_error(key) {
        Some(why) => Err(OxidGeneError::Validation(format!(
            "invalid crop key: {why}"
        ))),
        None => Ok(()),
    }
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Stable object key for a job input or output artifact.
pub fn job_blob_key(job_id: Uuid, role: &str, extension: &str) -> Result<String, OxidGeneError> {
    if !matches!(role, "source" | "artifact") {
        return Err(OxidGeneError::Validation("invalid job blob role".into()));
    }
    if !extension
        .chars()
        .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(OxidGeneError::Validation(
            "invalid job blob extension".into(),
        ));
    }
    let suffix = if extension.is_empty() {
        String::new()
    } else {
        format!(".{extension}")
    };
    Ok(format!("jobs/{job_id}/{role}{suffix}"))
}

/// Stable object key for one of a job's additional input files.
pub fn job_input_blob_key(job_id: Uuid, index: usize) -> String {
    format!("jobs/{job_id}/input-{index}")
}

async fn file_digest(path: &Path) -> Result<(String, i64), OxidGeneError> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut digest = Sha256::new();
    let mut size = 0i64;
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        size = size
            .checked_add(read as i64)
            .ok_or_else(|| OxidGeneError::Validation("job blob is too large".into()))?;
    }
    let mut sha256 = String::with_capacity(64);
    for byte in digest.finalize() {
        use std::fmt::Write as _;
        let _ = write!(sha256, "{byte:02x}");
    }
    Ok((sha256, size))
}

/// The tree a content key belongs to; `None` for any other key.
pub fn content_key_tree(key: &str) -> Option<Uuid> {
    if content_key_error(key).is_some() {
        return None;
    }
    key.split('/').next()?.parse().ok()
}

/// Build the store key for a digest under a tree.
fn key_for(tree_id: Uuid, digest: &str, extension: &str) -> String {
    if extension.is_empty() {
        format!("{tree_id}/{}/{}/{digest}", &digest[0..2], &digest[2..4])
    } else {
        format!(
            "{tree_id}/{}/{}/{digest}.{extension}",
            &digest[0..2],
            &digest[2..4]
        )
    }
}

/// Reject anything that is not a key this store could have produced.
///
/// Keys reach us from the database, and `media.file_path` has always been free
/// text copied out of a GEDCOM `OBJE.FILE` tag — a file someone else authored.
/// Validating the shape rather than the resolved path means a key never gets
/// far enough to be joined onto the store root, so there is no window in which
/// `../../etc/shadow` is a `PathBuf` we are holding.
fn validate_key(key: &str) -> Result<(), OxidGeneError> {
    #[cfg(feature = "auth")]
    if let Some(user_key) = key.strip_prefix("users/") {
        return match user_key_error(user_key) {
            Some(why) => Err(OxidGeneError::Validation(format!(
                "invalid media storage key: {why}"
            ))),
            None => Ok(()),
        };
    }
    let checked = match key.strip_prefix("jobs/") {
        Some(job_key) => job_key_error(job_key),
        None if key.split('/').nth(1) == Some(CROPS) => crop_key_error(key),
        None => content_key_error(key),
    };
    match checked {
        Some(why) => Err(OxidGeneError::Validation(format!(
            "invalid media storage key: {why}"
        ))),
        None => Ok(()),
    }
}

/// What is wrong with a user-scoped key, `users/` stripped, if anything:
/// the only one is an avatar, `{user_id}/avatar/{sha256}-{256|64}.jpg`.
#[cfg(feature = "auth")]
fn user_key_error(user_key: &str) -> Option<&'static str> {
    let mut parts = user_key.split('/');
    let (Some(user_id), Some("avatar"), Some(file), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Some("expected users/{user_id}/avatar/{sha256}-{size}.jpg");
    };
    if Uuid::parse_str(user_id).is_err() {
        return Some("user segment is not a UUID");
    }
    let Some((digest, size)) = file
        .strip_suffix(".jpg")
        .and_then(|stem| stem.split_once('-'))
    else {
        return Some("invalid avatar file name");
    };
    let hex = digest.len() == 64
        && digest
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    (!hex || !matches!(size, "256" | "64")).then_some("invalid avatar file name")
}

/// What is wrong with a job blob key, `jobs/` stripped, if anything.
fn job_key_error(job_key: &str) -> Option<&'static str> {
    let mut parts = job_key.split('/');
    let (Some(job_id), Some(file), None) = (parts.next(), parts.next(), parts.next()) else {
        return Some("expected jobs/{job_id}/{source|artifact|input-N|created-N}[.ext]");
    };
    if Uuid::parse_str(job_id).is_err() {
        return Some("job segment is not a UUID");
    }
    let (role, extension) = file.split_once('.').unwrap_or((file, ""));
    let numbered = |prefix: &str| {
        role.strip_prefix(prefix).is_some_and(|index| {
            !index.is_empty() && index.chars().all(|character| character.is_ascii_digit())
        })
    };
    let numbered_input = numbered("input-") || numbered("created-");
    let known_role = matches!(role, "source" | "artifact") || numbered_input;
    let plain_extension = extension
        .chars()
        .all(|character| character.is_ascii_alphanumeric());
    (!known_role || !plain_extension).then_some("invalid job blob name")
}

/// What is wrong with a content-addressed key, `{tree}/{aa}/{bb}/{digest}`,
/// if anything.
fn content_key_error(key: &str) -> Option<&'static str> {
    let mut parts = key.split('/');
    let (Some(tree), Some(a), Some(b), Some(file), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Some("expected {tree}/{aa}/{bb}/{digest}[.ext]");
    };
    if Uuid::parse_str(tree).is_err() {
        return Some("first segment is not a tree UUID");
    }
    let is_lower_hex = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_uppercase())
    };
    let fan_out = |segment: &str| segment.len() == 2 && is_lower_hex(segment);
    if !fan_out(a) || !fan_out(b) {
        return Some("fan-out segments must be two lowercase hex digits");
    }
    let (digest, extension) = file.split_once('.').unwrap_or((file, ""));
    if digest.len() != 64 || !is_lower_hex(digest) {
        return Some("file name must be a 64-character lowercase hex digest");
    }
    if !extension.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some("extension must be alphanumeric");
    }
    (a != &digest[0..2] || b != &digest[2..4]).then_some("fan-out segments do not match the digest")
}

/// A [`MediaStore`] backed by a directory on the local filesystem.
#[derive(Debug, Clone)]
pub struct FsStore {
    root: PathBuf,
}

impl FsStore {
    /// Create a store rooted at `root`. The directory is created on first
    /// write, so pointing at a path that does not exist yet is fine.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The directory this store writes into.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(&self, key: &str) -> Result<PathBuf, OxidGeneError> {
        validate_key(key)?;
        Ok(self.root.join(key))
    }
}

#[async_trait::async_trait]
impl MediaStore for FsStore {
    async fn put_content(
        &self,
        key: &str,
        sha256: String,
        bytes: Bytes,
    ) -> Result<StoredObject, OxidGeneError> {
        let path = self.path_for(key)?;
        let size = bytes.len() as i64;

        if tokio::fs::metadata(&path).await.is_ok() {
            return Ok(StoredObject {
                key: key.to_string(),
                sha256,
                size,
                deduplicated: true,
            });
        }

        write_replacing(&path, &bytes).await?;
        Ok(StoredObject {
            key: key.to_string(),
            sha256,
            size,
            deduplicated: false,
        })
    }

    async fn put_content_file(
        &self,
        key: &str,
        sha256: String,
        size: i64,
        source: &Path,
    ) -> Result<StoredObject, OxidGeneError> {
        let destination = self.path_for(key)?;
        let stored = |deduplicated| StoredObject {
            key: key.to_string(),
            sha256: sha256.clone(),
            size,
            deduplicated,
        };
        if tokio::fs::metadata(&destination).await.is_ok() {
            return Ok(stored(true));
        }
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let temp = destination.with_extension(format!("part-{}", Uuid::now_v7()));
        tokio::fs::copy(source, &temp).await?;
        if let Err(error) = tokio::fs::rename(&temp, &destination).await {
            let _ = tokio::fs::remove_file(&temp).await;
            return Err(error.into());
        }
        Ok(stored(false))
    }

    async fn put_job_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError> {
        if !key.starts_with("jobs/") {
            return Err(OxidGeneError::Validation("not a job key".into()));
        }
        write_replacing(&self.path_for(key)?, bytes).await
    }

    #[cfg(feature = "auth")]
    async fn put_user_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError> {
        if !key.starts_with("users/") {
            return Err(OxidGeneError::Validation("not a user key".into()));
        }
        write_replacing(&self.path_for(key)?, bytes).await
    }

    async fn job_keys(&self, job_id: Uuid) -> Result<Vec<String>, OxidGeneError> {
        let directory = self.root.join("jobs").join(job_id.to_string());
        let mut entries = match tokio::fs::read_dir(&directory).await {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut keys = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            if let Some(name) = entry.file_name().to_str() {
                let key = format!("jobs/{job_id}/{name}");
                // A temporary file of a write under way is no key.
                if validate_key(&key).is_ok() {
                    keys.push(key);
                }
            }
        }
        Ok(keys)
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, OxidGeneError> {
        let path = self.path_for(key)?;
        tokio::fs::read(&path).await.map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                OxidGeneError::Internal(format!("media file missing from store: {key}"))
            } else {
                OxidGeneError::Io(err)
            }
        })
    }

    async fn put_file(&self, key: &str, source: &Path) -> Result<StoredObject, OxidGeneError> {
        let destination = self.path_for(key)?;
        let (sha256, size) = file_digest(source).await?;
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let temp = destination.with_extension(format!("part-{}", Uuid::now_v7()));
        tokio::fs::copy(source, &temp).await?;
        if let Err(error) = tokio::fs::rename(&temp, &destination).await {
            let _ = tokio::fs::remove_file(&temp).await;
            return Err(error.into());
        }
        Ok(StoredObject {
            key: key.to_string(),
            sha256,
            size,
            deduplicated: false,
        })
    }

    async fn get_to_file(&self, key: &str, destination: &Path) -> Result<(), OxidGeneError> {
        let source = self.path_for(key)?;
        tokio::fs::copy(source, destination).await?;
        Ok(())
    }

    async fn get_stream(&self, key: &str) -> Result<BlobStream, OxidGeneError> {
        let file = tokio::fs::File::open(self.path_for(key)?).await?;
        Ok(Box::pin(futures_util::stream::try_unfold(
            file,
            |mut file| async move {
                let mut buffer = vec![0; 1024 * 1024];
                let read = file.read(&mut buffer).await?;
                if read == 0 {
                    Ok(None)
                } else {
                    buffer.truncate(read);
                    Ok(Some((Bytes::from(buffer), file)))
                }
            },
        )))
    }

    async fn exists(&self, key: &str) -> bool {
        match self.path_for(key) {
            Ok(path) => tokio::fs::metadata(&path).await.is_ok(),
            Err(_) => false,
        }
    }

    async fn delete(&self, key: &str) -> Result<(), OxidGeneError> {
        let path = self.path_for(key)?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    async fn delete_tree(&self, tree_id: Uuid) -> Result<(), OxidGeneError> {
        remove_dir(&self.root.join(tree_id.to_string())).await
    }

    async fn delete_job(&self, job_id: Uuid) -> Result<(), OxidGeneError> {
        remove_dir(&self.root.join("jobs").join(job_id.to_string())).await
    }

    async fn job_ids(&self) -> Result<Vec<Uuid>, OxidGeneError> {
        let mut entries = match tokio::fs::read_dir(self.root.join("jobs")).await {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut ids = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            if let Some(id) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    async fn put_crop(&self, key: &str, bytes: Bytes) -> Result<(), OxidGeneError> {
        require_crop_key(key)?;
        write_replacing(&self.path_for(key)?, &bytes).await
    }

    async fn crop_objects(&self, tree_id: Uuid) -> Result<Vec<StoredCrop>, OxidGeneError> {
        let crops = self.root.join(tree_id.to_string()).join(CROPS);
        let mut found = Vec::new();
        for vignette in directory_names(&crops).await? {
            for name in directory_names(&crops.join(&vignette)).await? {
                let key = format!("{tree_id}/{CROPS}/{vignette}/{name}");
                // A temporary file of a write under way is no crop.
                let Some((_, vignette_id)) = crop_key_owner(&key) else {
                    continue;
                };
                let size = tokio::fs::metadata(self.root.join(&key))
                    .await
                    .map_or(0, |metadata| metadata.len());
                found.push(StoredCrop {
                    key,
                    vignette_id,
                    size,
                });
            }
        }
        Ok(found)
    }

    async fn delete_crops(
        &self,
        tree_id: Uuid,
        vignette_id: Option<Uuid>,
    ) -> Result<(), OxidGeneError> {
        let crops = self.root.join(tree_id.to_string()).join(CROPS);
        match vignette_id {
            Some(vignette_id) => remove_dir(&crops.join(vignette_id.to_string())).await,
            None => remove_dir(&crops).await,
        }
    }

    async fn tree_ids(&self) -> Result<Vec<Uuid>, OxidGeneError> {
        Ok(directory_names(&self.root)
            .await?
            .iter()
            .filter_map(|name| name.parse().ok())
            .collect())
    }
}

/// The names of the entries of directory `path`; none when it is missing
/// or is no directory.
async fn directory_names(path: &Path) -> Result<Vec<String>, OxidGeneError> {
    let mut entries = match tokio::fs::read_dir(path).await {
        Ok(entries) => entries,
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err.into()),
    };
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        if let Some(name) = entry.file_name().to_str() {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// Write `bytes` at `path`, beside it first and then renamed into place: a
/// reader that finds the final name finds the whole file. A write killed
/// halfway leaves a stray temporary file, never a truncated one that would
/// then be trusted as a match for its own digest.
async fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), OxidGeneError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut temp_name = path.file_name().unwrap_or_default().to_os_string();
    temp_name.push(format!(".part-{}", Uuid::now_v7()));
    let temp = path.with_file_name(temp_name);
    tokio::fs::write(&temp, bytes).await?;
    if let Err(err) = tokio::fs::rename(&temp, path).await {
        let _ = tokio::fs::remove_file(&temp).await;
        return Err(err.into());
    }
    Ok(())
}

/// Remove the directory at `path` and everything in it; a missing one is
/// already removed.
async fn remove_dir(path: &Path) -> Result<(), OxidGeneError> {
    match tokio::fs::remove_dir_all(path).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Connection settings for an S3-compatible media store.
#[cfg(feature = "s3")]
pub struct S3StoreConfig {
    pub bucket: String,
    pub region: String,
    pub endpoint: Option<String>,
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// A [`MediaStore`] backed by an S3-compatible object store.
#[cfg(feature = "s3")]
pub struct S3Store {
    store: object_store::aws::AmazonS3,
}

#[cfg(feature = "s3")]
impl std::fmt::Debug for S3Store {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("S3Store").finish_non_exhaustive()
    }
}

/// Whether `endpoint` is a plain `http://` URL whose host is not loopback.
#[cfg(feature = "s3")]
fn plain_http_off_loopback(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    !loopback
}

#[cfg(feature = "s3")]
impl S3Store {
    pub fn new(config: S3StoreConfig) -> Result<Self, OxidGeneError> {
        // Plain HTTP is for a development store on this machine or a trusted
        // private network: media and credentials cross it unencrypted.
        let allow_http = config
            .endpoint
            .as_deref()
            .is_some_and(|endpoint| endpoint.starts_with("http://"));
        if config
            .endpoint
            .as_deref()
            .is_some_and(plain_http_off_loopback)
        {
            tracing::warn!(
                error = "s3_plain_http",
                "the S3 endpoint uses plain HTTP beyond loopback: media and signed requests cross the network unencrypted"
            );
        }
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(config.bucket)
            .with_region(config.region)
            .with_access_key_id(config.access_key_id)
            .with_secret_access_key(config.secret_access_key)
            .with_allow_http(allow_http)
            .with_virtual_hosted_style_request(false);
        if let Some(endpoint) = config.endpoint {
            builder = builder.with_endpoint(endpoint);
        }
        let store = builder
            .build()
            .map_err(|error| s3_error("configuration", &error))?;
        Ok(Self { store })
    }

    fn location(key: &str) -> Result<object_store::path::Path, OxidGeneError> {
        validate_key(key)?;
        object_store::path::Path::parse(key).map_err(|_| {
            OxidGeneError::Validation("invalid media storage key: invalid object path".into())
        })
    }
}

/// The error of a failed S3 `operation`, logged with the bounded kind of
/// its cause — never the cause's message, which names object paths.
///
/// A missing object is the same I/O "not found" the filesystem store
/// reports, so callers see one error whichever backend holds the media.
#[cfg(feature = "s3")]
fn s3_error(operation: &'static str, error: &object_store::Error) -> OxidGeneError {
    let kind = s3_error_kind(error);
    tracing::warn!(
        error = "s3_storage",
        error.kind = kind,
        operation,
        "S3 media storage operation failed"
    );
    if kind == "not_found" {
        return OxidGeneError::Io(std::io::ErrorKind::NotFound.into());
    }
    OxidGeneError::Internal(format!("S3 media storage {operation} failed"))
}

/// Send `file` through the multipart `upload`, then complete it. On any
/// failure the upload is aborted, so that the parts already sent do not
/// stay in the bucket as an incomplete upload, invisible and billed
/// (`finish` aborts its own failures).
#[cfg(feature = "s3")]
async fn upload_file(
    upload: Box<dyn object_store::MultipartUpload>,
    file: &mut tokio::fs::File,
) -> Result<(), OxidGeneError> {
    let mut writer = WriteMultipart::new(upload);
    let mut buffer = vec![0; 1024 * 1024];
    let copied = async {
        loop {
            let read = file.read(&mut buffer).await?;
            if read == 0 {
                return Ok(());
            }
            writer
                .wait_for_capacity(4)
                .await
                .map_err(|error| s3_error("multipart write", &error))?;
            writer.write(&buffer[..read]);
        }
    }
    .await;
    if let Err(error) = copied {
        if let Err(abort) = writer.abort().await {
            tracing::warn!(
                error = "s3_storage",
                error.kind = s3_error_kind(&abort),
                operation = "multipart abort",
                "S3 media storage operation failed"
            );
        }
        return Err(error);
    }
    writer
        .finish()
        .await
        .map(drop)
        .map_err(|error| s3_error("multipart finish", &error))
}

/// The bounded category of an S3 failure: what an operator needs to tell
/// bad credentials from a missing bucket or an unreachable service.
#[cfg(feature = "s3")]
fn s3_error_kind(error: &object_store::Error) -> &'static str {
    match error {
        object_store::Error::NotFound { .. } => "not_found",
        object_store::Error::PermissionDenied { .. } => "permission_denied",
        object_store::Error::Unauthenticated { .. } => "unauthenticated",
        object_store::Error::AlreadyExists { .. } | object_store::Error::Precondition { .. } => {
            "conflict"
        }
        object_store::Error::InvalidPath { .. } => "invalid_path",
        object_store::Error::NotSupported { .. } | object_store::Error::NotImplemented { .. } => {
            "not_supported"
        }
        _ => "other",
    }
}

#[cfg(feature = "s3")]
#[async_trait::async_trait]
impl MediaStore for S3Store {
    async fn put_content(
        &self,
        key: &str,
        sha256: String,
        bytes: Bytes,
    ) -> Result<StoredObject, OxidGeneError> {
        let location = Self::location(key)?;
        let size = bytes.len() as i64;

        match self.store.head(&location).await {
            Ok(_) => {
                return Ok(StoredObject {
                    key: key.to_string(),
                    sha256,
                    size,
                    deduplicated: true,
                });
            }
            Err(object_store::Error::NotFound { .. }) => {}
            Err(error) => return Err(s3_error("lookup", &error)),
        }

        self.store
            .put(&location, bytes.into())
            .await
            .map_err(|error| s3_error("write", &error))?;

        Ok(StoredObject {
            key: key.to_string(),
            sha256,
            size,
            deduplicated: false,
        })
    }

    async fn put_content_file(
        &self,
        key: &str,
        sha256: String,
        size: i64,
        path: &Path,
    ) -> Result<StoredObject, OxidGeneError> {
        let location = Self::location(key)?;
        let stored = |deduplicated| StoredObject {
            key: key.to_string(),
            sha256: sha256.clone(),
            size,
            deduplicated,
        };
        match self.store.head(&location).await {
            Ok(_) => return Ok(stored(true)),
            Err(object_store::Error::NotFound { .. }) => {}
            Err(error) => return Err(s3_error("lookup", &error)),
        }
        let mut file = tokio::fs::File::open(path).await?;
        let upload = self
            .store
            .put_multipart(&location)
            .await
            .map_err(|error| s3_error("multipart start", &error))?;
        upload_file(upload, &mut file).await?;
        Ok(stored(false))
    }

    async fn put_job_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError> {
        if !key.starts_with("jobs/") {
            return Err(OxidGeneError::Validation("not a job key".into()));
        }
        self.store
            .put(&Self::location(key)?, bytes.to_vec().into())
            .await
            .map(drop)
            .map_err(|error| s3_error("write", &error))
    }

    #[cfg(feature = "auth")]
    async fn put_user_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), OxidGeneError> {
        if !key.starts_with("users/") {
            return Err(OxidGeneError::Validation("not a user key".into()));
        }
        self.store
            .put(&Self::location(key)?, bytes.to_vec().into())
            .await
            .map(drop)
            .map_err(|error| s3_error("write", &error))
    }

    async fn job_keys(&self, job_id: Uuid) -> Result<Vec<String>, OxidGeneError> {
        let prefix = object_store::path::Path::from_iter(["jobs".to_string(), job_id.to_string()]);
        let objects: Vec<_> = self
            .store
            .list(Some(&prefix))
            .try_collect()
            .await
            .map_err(|error| s3_error("job listing", &error))?;
        Ok(objects
            .into_iter()
            .map(|object| object.location.to_string())
            .filter(|key| validate_key(key).is_ok())
            .collect())
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, OxidGeneError> {
        let location = Self::location(key)?;
        let object = self
            .store
            .get(&location)
            .await
            .map_err(|error| s3_error("read", &error))?;
        let bytes = object
            .bytes()
            .await
            .map_err(|error| s3_error("read", &error))?;
        // The buffer itself when nothing else holds it, not a copy of it.
        Ok(Vec::from(bytes))
    }

    async fn put_file(&self, key: &str, path: &Path) -> Result<StoredObject, OxidGeneError> {
        let location = Self::location(key)?;
        let (sha256, size) = file_digest(path).await?;
        // Opened before the upload starts, so that a missing file starts
        // none.
        let mut file = tokio::fs::File::open(path).await?;
        let upload = self
            .store
            .put_multipart(&location)
            .await
            .map_err(|error| s3_error("multipart start", &error))?;
        upload_file(upload, &mut file).await?;
        Ok(StoredObject {
            key: key.to_string(),
            sha256,
            size,
            deduplicated: false,
        })
    }

    async fn get_to_file(&self, key: &str, path: &Path) -> Result<(), OxidGeneError> {
        let location = Self::location(key)?;
        let object = self
            .store
            .get(&location)
            .await
            .map_err(|error| s3_error("read", &error))?;
        let mut stream = object.into_stream();
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .await?;
        while let Some(chunk) = stream
            .try_next()
            .await
            .map_err(|error| s3_error("stream read", &error))?
        {
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(())
    }

    async fn get_stream(&self, key: &str) -> Result<BlobStream, OxidGeneError> {
        let location = Self::location(key)?;
        let result = self
            .store
            .get(&location)
            .await
            .map_err(|error| s3_error("get", &error))?;
        Ok(Box::pin(
            result
                .into_stream()
                .map_err(|error| s3_error("stream read", &error)),
        ))
    }

    async fn exists(&self, key: &str) -> bool {
        let Ok(location) = Self::location(key) else {
            return false;
        };
        self.store.head(&location).await.is_ok()
    }

    async fn delete(&self, key: &str) -> Result<(), OxidGeneError> {
        let location = Self::location(key)?;
        match self.store.delete(&location).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(error) => Err(s3_error("delete", &error)),
        }
    }

    async fn delete_tree(&self, tree_id: Uuid) -> Result<(), OxidGeneError> {
        self.delete_prefix(&object_store::path::Path::from(tree_id.to_string()))
            .await
            .map_err(|error| s3_error("tree delete", &error))
    }

    async fn delete_job(&self, job_id: Uuid) -> Result<(), OxidGeneError> {
        let prefix = object_store::path::Path::from_iter(["jobs".to_string(), job_id.to_string()]);
        self.delete_prefix(&prefix)
            .await
            .map_err(|error| s3_error("job delete", &error))
    }

    async fn job_ids(&self) -> Result<Vec<Uuid>, OxidGeneError> {
        let listing = self
            .store
            .list_with_delimiter(Some(&object_store::path::Path::from("jobs")))
            .await
            .map_err(|error| s3_error("job listing", &error))?;
        Ok(listing
            .common_prefixes
            .iter()
            .filter_map(|prefix| prefix.filename()?.parse().ok())
            .collect())
    }

    async fn put_crop(&self, key: &str, bytes: Bytes) -> Result<(), OxidGeneError> {
        require_crop_key(key)?;
        self.store
            .put(&Self::location(key)?, bytes.into())
            .await
            .map(drop)
            .map_err(|error| s3_error("write", &error))
    }

    async fn crop_objects(&self, tree_id: Uuid) -> Result<Vec<StoredCrop>, OxidGeneError> {
        let prefix = object_store::path::Path::from_iter([tree_id.to_string(), CROPS.to_string()]);
        let objects: Vec<_> = self
            .store
            .list(Some(&prefix))
            .try_collect()
            .await
            .map_err(|error| s3_error("crop listing", &error))?;
        Ok(objects
            .into_iter()
            .filter_map(|object| {
                let key = object.location.to_string();
                let (_, vignette_id) = crop_key_owner(&key)?;
                Some(StoredCrop {
                    key,
                    vignette_id,
                    size: object.size,
                })
            })
            .collect())
    }

    async fn delete_crops(
        &self,
        tree_id: Uuid,
        vignette_id: Option<Uuid>,
    ) -> Result<(), OxidGeneError> {
        let mut segments = vec![tree_id.to_string(), CROPS.to_string()];
        segments.extend(vignette_id.map(|id| id.to_string()));
        self.delete_prefix(&object_store::path::Path::from_iter(segments))
            .await
            .map_err(|error| s3_error("crop delete", &error))
    }

    async fn tree_ids(&self) -> Result<Vec<Uuid>, OxidGeneError> {
        let listing = self
            .store
            .list_with_delimiter(None)
            .await
            .map_err(|error| s3_error("tree listing", &error))?;
        Ok(listing
            .common_prefixes
            .iter()
            .filter_map(|prefix| prefix.filename()?.parse().ok())
            .collect())
    }
}

#[cfg(feature = "s3")]
impl S3Store {
    /// Delete every object under `prefix`.
    async fn delete_prefix(
        &self,
        prefix: &object_store::path::Path,
    ) -> Result<(), object_store::Error> {
        let locations = self
            .store
            .list(Some(prefix))
            .map_ok(|object| object.location)
            .boxed();
        self.store
            .delete_stream(locations)
            .try_collect::<Vec<_>>()
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::TryStreamExt;

    /// A scratch directory that cleans up when the test ends.
    struct TempRoot(tempfile::TempDir);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            Self(
                tempfile::Builder::new()
                    .prefix(&format!("oxidgene-store-{tag}-"))
                    .tempdir()
                    .expect("create temp root"),
            )
        }
    }

    fn tree() -> Uuid {
        Uuid::now_v7()
    }

    #[test]
    fn the_digest_of_the_empty_input_is_the_known_sha256() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_key_fans_out_on_the_first_four_digest_characters() {
        let id = Uuid::nil();
        let digest = "a".repeat(64);
        assert_eq!(
            key_for(id, &digest, "jpg"),
            format!("{id}/aa/aa/{digest}.jpg")
        );
    }

    #[test]
    fn an_extensionless_key_has_no_trailing_dot() {
        let id = Uuid::nil();
        let digest = "b".repeat(64);
        assert_eq!(key_for(id, &digest, ""), format!("{id}/bb/bb/{digest}"));
    }

    #[test]
    fn keys_this_store_produces_validate() {
        let id = tree();
        validate_key(&key_for(id, &sha256_hex(b"scan"), "jpg")).expect("own key is valid");
        validate_key(&key_for(id, &sha256_hex(b"scan"), "")).expect("extensionless key is valid");
        validate_key(&job_input_blob_key(id, 12)).expect("job input key is valid");
    }

    #[test]
    fn a_gedcom_style_relative_path_is_not_a_key() {
        // What `media.file_path` actually holds for a GEDCOM-imported row.
        for path in [
            "media/photo.jpg",
            "../../etc/shadow",
            "/var/lib/oxidgene/x.jpg",
            "C:\\Users\\x\\photo.jpg",
            "",
        ] {
            assert!(
                validate_key(path).is_err(),
                "{path} should not validate as a store key"
            );
        }
    }

    #[test]
    fn traversal_dressed_up_as_a_key_is_rejected() {
        let id = tree();
        let digest = sha256_hex(b"x");
        // Right shape, wrong segments — each one a way of climbing out.
        for key in [
            format!("../{id}/{}/{}/{digest}.jpg", &digest[0..2], &digest[2..4]),
            format!("{id}/../../etc/{digest}.jpg"),
            format!("{id}/{}/{}/../{digest}.jpg", &digest[0..2], &digest[2..4]),
        ] {
            assert!(validate_key(&key).is_err(), "{key} should be rejected");
        }
    }

    #[test]
    fn fan_out_segments_must_agree_with_the_digest() {
        let id = tree();
        let digest = sha256_hex(b"x");
        let forged = format!("{id}/00/00/{digest}.jpg");
        assert!(validate_key(&forged).is_err());
    }

    #[tokio::test]
    async fn a_stored_file_reads_back_byte_for_byte() {
        let root = TempRoot::new("roundtrip");
        let store = FsStore::new(root.0.path());
        let id = tree();

        let stored = store
            .put(id, "jpg", Bytes::from_static(b"not really a jpeg"))
            .await
            .unwrap();
        assert!(!stored.deduplicated);
        assert_eq!(stored.size, 17);
        assert_eq!(stored.sha256, sha256_hex(b"not really a jpeg"));
        assert_eq!(store.get(&stored.key).await.unwrap(), b"not really a jpeg");
    }

    #[tokio::test]
    async fn a_job_blob_copies_between_files_without_using_the_media_namespace() {
        let root = TempRoot::new("job-blob");
        let source = root.0.path().join("source.tmp");
        let destination = root.0.path().join("destination.tmp");
        tokio::fs::write(&source, b"genealogy archive")
            .await
            .unwrap();
        let store = FsStore::new(root.0.path().join("store"));
        let key = job_blob_key(Uuid::now_v7(), "source", "ged").unwrap();

        let stored = store.put_file(&key, &source).await.unwrap();
        store.get_to_file(&key, &destination).await.unwrap();

        assert_eq!(stored.key, key);
        assert_eq!(stored.size, 17);
        assert_eq!(stored.sha256, sha256_hex(b"genealogy archive"));
        assert_eq!(
            tokio::fs::read(destination).await.unwrap(),
            b"genealogy archive"
        );
    }

    #[tokio::test]
    async fn a_job_blob_streams_back_in_order() {
        let root = TempRoot::new("job-stream");
        let source = root.0.path().join("source.tmp");
        tokio::fs::write(&source, b"streamed archive")
            .await
            .unwrap();
        let store = FsStore::new(root.0.path().join("store"));
        let key = job_blob_key(Uuid::now_v7(), "artifact", "gdz").unwrap();
        store.put_file(&key, &source).await.unwrap();

        let chunks = store
            .get_stream(&key)
            .await
            .unwrap()
            .try_collect::<Vec<_>>()
            .await
            .unwrap();

        assert_eq!(chunks.concat(), b"streamed archive");
    }

    #[tokio::test]
    async fn storing_the_same_bytes_twice_writes_one_file() {
        let root = TempRoot::new("dedup");
        let store = FsStore::new(root.0.path());
        let id = tree();

        let first = store
            .put(id, "jpg", Bytes::from_static(b"census page"))
            .await
            .unwrap();
        let second = store
            .put(id, "jpg", Bytes::from_static(b"census page"))
            .await
            .unwrap();

        assert_eq!(first.key, second.key);
        assert!(!first.deduplicated);
        assert!(second.deduplicated, "the second write should be a no-op");
    }

    #[tokio::test]
    async fn two_trees_do_not_share_a_key() {
        let root = TempRoot::new("scoping");
        let store = FsStore::new(root.0.path());

        let a = store
            .put(tree(), "jpg", Bytes::from_static(b"shared photo"))
            .await
            .unwrap();
        let b = store
            .put(tree(), "jpg", Bytes::from_static(b"shared photo"))
            .await
            .unwrap();

        assert_ne!(a.key, b.key, "tree scoping is what makes purge safe");
        assert!(!b.deduplicated);
    }

    #[tokio::test]
    async fn deleting_a_tree_takes_its_files_and_leaves_the_others() {
        let root = TempRoot::new("purge");
        let store = FsStore::new(root.0.path());
        let doomed = tree();
        let kept = tree();

        let a = store
            .put(doomed, "jpg", Bytes::from_static(b"one"))
            .await
            .unwrap();
        let b = store
            .put(kept, "jpg", Bytes::from_static(b"two"))
            .await
            .unwrap();

        store.delete_tree(doomed).await.unwrap();

        assert!(!store.exists(&a.key).await);
        assert!(store.exists(&b.key).await);
    }

    #[tokio::test]
    async fn deleting_what_is_not_there_is_not_an_error() {
        let root = TempRoot::new("idempotent-delete");
        let store = FsStore::new(root.0.path());
        let key = key_for(tree(), &sha256_hex(b"never stored"), "jpg");

        store.delete(&key).await.expect("delete is idempotent");
        store.delete_tree(tree()).await.expect("so is delete_tree");
    }

    #[tokio::test]
    async fn a_missing_file_reads_as_internal_not_as_a_bare_io_error() {
        let root = TempRoot::new("missing");
        let store = FsStore::new(root.0.path());
        let key = key_for(tree(), &sha256_hex(b"absent"), "jpg");

        // The row says the bytes exist and they do not: that is our
        // inconsistency to report, not a 404 the client can act on.
        let err = store.get(&key).await.unwrap_err();
        assert!(matches!(err, OxidGeneError::Internal(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn reading_a_non_key_never_touches_the_filesystem() {
        let root = TempRoot::new("traversal-read");
        let store = FsStore::new(root.0.path());

        let err = store.get("../../etc/passwd").await.unwrap_err();
        assert!(matches!(err, OxidGeneError::Validation(_)), "got {err:?}");
        assert!(!store.exists("../../etc/passwd").await);
    }

    #[tokio::test]
    async fn a_partial_write_leaves_nothing_addressable_behind() {
        let root = TempRoot::new("no-partials");
        let store = FsStore::new(root.0.path());
        let id = tree();

        let stored = store
            .put(id, "png", Bytes::from_static(b"complete"))
            .await
            .unwrap();
        let dir = root
            .0
            .path()
            .join(&stored.key)
            .parent()
            .unwrap()
            .to_path_buf();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();

        assert_eq!(names.len(), 1, "temp files should not survive: {names:?}");
        assert!(names[0].ends_with(".png"));
    }

    #[cfg(feature = "s3")]
    #[test]
    fn plain_http_is_flagged_only_beyond_loopback() {
        for endpoint in [
            "http://127.0.0.1:9000",
            "http://localhost:9000/",
            "http://[::1]:9000",
            "https://s3.example.invalid",
        ] {
            assert!(!plain_http_off_loopback(endpoint), "{endpoint}");
        }
        for endpoint in [
            "http://rustfs.storage.svc.cluster.local:9000",
            "http://192.0.2.10:9000",
            "http://[2001:db8::1]:9000",
        ] {
            assert!(plain_http_off_loopback(endpoint), "{endpoint}");
        }
    }

    #[cfg(feature = "s3")]
    #[test]
    fn an_s3_failure_keeps_its_kind_and_a_missing_object_is_not_found() {
        let missing = object_store::Error::NotFound {
            path: "tree/aa/bb/digest.jpg".into(),
            source: "absent".into(),
        };
        assert!(matches!(
            s3_error("read", &missing),
            OxidGeneError::Io(error) if error.kind() == std::io::ErrorKind::NotFound
        ));

        let denied = object_store::Error::PermissionDenied {
            path: "tree/aa/bb/digest.jpg".into(),
            source: "denied".into(),
        };
        assert_eq!(s3_error_kind(&denied), "permission_denied");
        assert!(matches!(
            s3_error("write", &denied),
            OxidGeneError::Internal(_)
        ));
    }

    #[cfg(feature = "s3")]
    #[tokio::test]
    #[ignore = "needs the RustFS service of docker/docker-compose.yml: run by `just test-s3`"]
    async fn s3_round_trip_deduplication_and_tree_deletion() {
        let store = S3Store::new(S3StoreConfig {
            bucket: "oxidgene-media".to_string(),
            region: "us-east-1".to_string(),
            endpoint: Some("http://127.0.0.1:9000".to_string()),
            access_key_id: "oxidgene-admin".to_string(),
            secret_access_key: "oxidgene-development-secret".to_string(),
        })
        .expect("build RustFS store");
        let doomed = tree();
        let kept = tree();

        let first = store
            .put(doomed, "ged", Bytes::from_static(b"0 HEAD\n0 TRLR\n"))
            .await
            .unwrap();
        let duplicate = store
            .put(doomed, "ged", Bytes::from_static(b"0 HEAD\n0 TRLR\n"))
            .await
            .unwrap();
        let survivor = store
            .put(kept, "gw", Bytes::from_static(b"encoding: utf-8\n"))
            .await
            .unwrap();

        assert!(!first.deduplicated);
        assert!(duplicate.deduplicated);
        assert_eq!(store.get(&first.key).await.unwrap(), b"0 HEAD\n0 TRLR\n");

        store.delete_tree(doomed).await.unwrap();
        assert!(!store.exists(&first.key).await);
        assert!(store.exists(&survivor.key).await);

        store.delete(&survivor.key).await.unwrap();
        store.delete(&survivor.key).await.unwrap();

        // Crops: written, listed, read back, deleted by vignette and by tree.
        let tree_id = tree();
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        let card = crop_key(tree_id, first, &sha256_hex(b"card"), "card");
        let thumbnail = crop_key(tree_id, first, &sha256_hex(b"thumbnail"), "thumbnail");
        let other = crop_key(tree_id, second, &sha256_hex(b"other"), "card");
        for key in [&card, &thumbnail, &other] {
            store
                .put_crop(key, Bytes::from(key.clone().into_bytes()))
                .await
                .unwrap();
        }
        assert_eq!(store.get(&card).await.unwrap(), card.as_bytes());
        let mut listed = store.crop_objects(tree_id).await.unwrap();
        listed.sort_by(|a, b| a.key.cmp(&b.key));
        let mut expected = vec![card.clone(), thumbnail.clone(), other.clone()];
        expected.sort();
        assert_eq!(
            listed
                .iter()
                .map(|crop| crop.key.clone())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(listed.iter().all(|crop| crop.size > 0));
        assert!(store.tree_ids().await.unwrap().contains(&tree_id));
        assert!(
            store
                .put_crop(&key_for(tree_id, &sha256_hex(b"x"), "jpg"), Bytes::new())
                .await
                .is_err(),
            "only a crop key takes a crop"
        );

        store.delete_crops(tree_id, Some(first)).await.unwrap();
        assert!(!store.exists(&card).await && !store.exists(&thumbnail).await);
        assert!(store.exists(&other).await, "another vignette keeps its own");
        store.delete_crops(tree_id, None).await.unwrap();
        assert!(store.crop_objects(tree_id).await.unwrap().is_empty());
    }

    /// A multipart upload that records whether it was aborted.
    #[cfg(feature = "s3")]
    #[derive(Debug)]
    struct RecordedUpload(std::sync::Arc<std::sync::atomic::AtomicBool>);

    #[cfg(feature = "s3")]
    #[async_trait::async_trait]
    impl object_store::MultipartUpload for RecordedUpload {
        fn put_part(&mut self, _data: object_store::PutPayload) -> object_store::UploadPart {
            Box::pin(async { Ok(()) })
        }

        async fn complete(&mut self) -> object_store::Result<object_store::PutResult> {
            Ok(object_store::PutResult {
                e_tag: None,
                version: None,
                extensions: object_store::Extensions::default(),
            })
        }

        async fn abort(&mut self) -> object_store::Result<()> {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    #[cfg(all(feature = "s3", unix))]
    #[tokio::test]
    async fn a_multipart_upload_whose_file_cannot_be_read_is_aborted() {
        let root = TempRoot::new("multipart");
        // A directory opens as a file on Unix, and fails at its first read.
        let mut unreadable = tokio::fs::File::open(root.0.path()).await.unwrap();
        let aborted = std::sync::Arc::default();
        let failed = upload_file(
            Box::new(RecordedUpload(std::sync::Arc::clone(&aborted))),
            &mut unreadable,
        )
        .await;
        assert!(failed.is_err());
        assert!(aborted.load(std::sync::atomic::Ordering::SeqCst));

        let readable = root.0.path().join("medium");
        std::fs::write(&readable, b"fictitious scan").unwrap();
        let mut readable = tokio::fs::File::open(readable).await.unwrap();
        let completed = std::sync::Arc::default();
        upload_file(
            Box::new(RecordedUpload(std::sync::Arc::clone(&completed))),
            &mut readable,
        )
        .await
        .unwrap();
        assert!(!completed.load(std::sync::atomic::Ordering::SeqCst));
    }
}
