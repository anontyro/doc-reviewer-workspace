//! Importing a revised file as a new version of a project document (F4 spec D19, D20).
use crate::document::{
    save_text, sha256_hex, CommandError, ErrorKind, OpenedDocument, Scope, MAX_BYTES,
};
use crate::domain::entities::{ProjectId, VersionOrigin};
use crate::project::{paths, versions};
use serde::Serialize;
use std::{fs, path::Path};

/// A file the user picked, held by Rust until they confirm. The web never sees the path or passes one back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub relative_path: String,
    pub bytes: Vec<u8>,
    pub hash: String,
}

/// What the confirmation dialog shows (D19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportCandidate {
    pub name: String,
    pub bytes: u64,
    pub hash: String,
    /// The file is the bytes of the current version, so importing it would change nothing.
    pub same_as_active: bool,
}

/// Reads the picked file with the limits the reader has: at most 10 MiB, UTF-8.
pub fn read_candidate(path: &Path) -> Result<(String, Vec<u8>), CommandError> {
    if fs::metadata(path).map_err(CommandError::io)?.len() > MAX_BYTES {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "file is larger than 10 MiB",
        ));
    }
    let bytes = fs::read(path).map_err(CommandError::io)?;
    if std::str::from_utf8(&bytes).is_err() {
        return Err(CommandError::new(
            ErrorKind::NotUtf8,
            "file is not UTF-8 text",
        ));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((name, bytes))
}

/// Describes `bytes` as an import into `relative_path`, and whether they equal the current version.
pub fn candidate(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    name: String,
    bytes: &[u8],
    now: &str,
) -> Result<ImportCandidate, CommandError> {
    let file = versions::ensure(root, project, relative_path, now)?;
    let hash = sha256_hex(bytes);
    let active = file
        .versions
        .iter()
        .find(|v| v.id == file.active_version_id)
        .map(|v| v.content_hash.clone());
    Ok(ImportCandidate {
        name,
        bytes: bytes.len() as u64,
        same_as_active: active.as_deref() == Some(hash.as_str()),
        hash,
    })
}

/// Makes `bytes` the new version of `active`, in an order where no step can lose bytes (D20):
/// pin the working file, write the snapshot, write the working file (backup first), write the index last.
/// `expected_hash` is the hash of the working text the user was shown. Returns the document as it now is on disk.
///
/// A crash after the snapshot leaves an unused snapshot. A crash after the working file leaves the new bytes on disk
/// with the index not yet naming them, and the next pin makes them a version of the old round.
pub fn run(
    active: &OpenedDocument,
    scope: &Scope,
    bytes: &[u8],
    expected_hash: &str,
    backup_dir: &Path,
    now: &str,
) -> Result<OpenedDocument, CommandError> {
    let (project, root, relative_path) = versions::project_scope(scope)?;
    paths::validate_relative(relative_path)?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| CommandError::new(ErrorKind::NotUtf8, "file is not UTF-8 text"))?;
    // (1) The file must still be what the user was shown.
    let working = paths::resolve_in_root(root, relative_path)?;
    let on_disk = fs::read(&working).map_err(CommandError::io)?;
    if sha256_hex(&on_disk) != expected_hash {
        return Err(CommandError::new(
            ErrorKind::Conflict,
            "the file changed on disk since it was opened",
        ));
    }
    // (2) Bytes that exist only in the working file become a version first.
    let (mut file, _) = versions::pin_working(root, project, relative_path, now)?;
    // Bytes of any stored version are refused: reusing an old version would open the new round on it, and that
    // version's own round and comments could no longer be reached from the history.
    let hash = sha256_hex(bytes);
    if let Some(v) = file.versions.iter().find(|v| v.content_hash == hash) {
        let message = if v.id == file.active_version_id {
            "the file is the same as the current version".to_string()
        } else {
            format!("the file is the same as version {}", v.version_number)
        };
        return Err(CommandError::new(ErrorKind::Invalid, message));
    }
    // (3) The new snapshot.
    let (version, added) = versions::add_version(&mut file, bytes, VersionOrigin::Imported, now)?;
    if added {
        versions::store_snapshot(root, &file.document_id, &version, bytes)?;
    }
    // (4) The working file, through the save path: backup first, atomic, permissions kept.
    let saved = save_text(active, text, expected_hash, backup_dir, now)?;
    // (5) The index, last, with the old round completed and a new one open.
    versions::start_round(&mut file, now)?;
    versions::save_index(root, &file)?;
    Ok(saved)
}
