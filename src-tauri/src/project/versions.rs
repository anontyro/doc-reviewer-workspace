//! Version snapshots and review rounds of a project document (F4 spec D1 to D5, D7).
//!
//! A document's folder `<root>/.review-workspace/versions/<document_id>/` holds `index.json` (a `VersionsFile`) and one
//! immutable snapshot per version. Snapshots are written once and never changed or deleted. The index is written last,
//! so a crash leaves at worst an unused snapshot.
use super::paths;
use crate::document::{project_document_id, sha256_hex, CommandError, ErrorKind, Scope, MAX_BYTES};
use crate::domain::entities::{
    DocumentId, DocumentVersion, ProjectId, ReviewRound, RoundId, RoundState, VersionId,
    VersionOrigin,
};
use crate::domain::schema_version::CURRENT_SCHEMA_VERSION;
use crate::domain::versions::VersionsFile;
use crate::store::atomic::{read_versioned_json, write_atomic, write_new};
use serde::Serialize;
use std::{
    fs,
    io::ErrorKind as IoKind,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

const INDEX: &str = "index.json";

// shortcut: one process-wide lock for every project, so two commands cannot both make version 1. Fine for one
// window. Revisit if several projects are ever worked on in parallel.
static LOCK: Mutex<()> = Mutex::new(());

fn locked() -> Result<MutexGuard<'static, ()>, CommandError> {
    LOCK.lock()
        .map_err(|_| CommandError::io("the version index is unavailable"))
}

fn invalid(msg: impl Into<String>) -> CommandError {
    CommandError::new(ErrorKind::Invalid, msg)
}

/// The project, folder and file name of a project document's scope. `invalid` for a Quick Open file (D7).
pub fn project_scope(scope: &Scope) -> Result<(&ProjectId, &Path, &str), CommandError> {
    match scope {
        Scope::Project {
            id,
            root,
            relative_path,
        } => Ok((id, root, relative_path)),
        Scope::QuickOpen => Err(invalid("only project documents have versions")),
    }
}

/// `<root>/.review-workspace/versions/<document_id>/`
pub fn dir(root: &Path, document: &DocumentId) -> PathBuf {
    root.join(".review-workspace")
        .join("versions")
        .join(String::from(document.clone()))
}

fn id_of<T: Serialize>(id: &T) -> String {
    serde_json::to_value(id)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Reads the index of `document`. A missing index is `None`. An unreadable, newer or foreign one is an error and is
/// never overwritten (F4 spec D1).
fn load(root: &Path, document: &DocumentId) -> Result<Option<VersionsFile>, CommandError> {
    let path = dir(root, document).join(INDEX);
    let Some(file) = read_versioned_json::<VersionsFile>(&path, "version index")? else {
        return Ok(None);
    };
    if &file.document_id != document {
        return Err(CommandError::io(format!(
            "the version index {} is unusable: it belongs to a different document",
            path.display()
        )));
    }
    // The index sits in a folder that can come from someone else: a snapshot is a file beside it, never a path.
    for v in &file.versions {
        let name = &v.snapshot_path;
        if name.is_empty() || name == ".." || name.starts_with('.') || name.contains(['/', '\\']) {
            return Err(CommandError::io(format!(
                "the version index {} is unusable: \"{name}\" is not a snapshot name",
                path.display()
            )));
        }
    }
    Ok(Some(file))
}

/// Writes the index. Call it last, after the snapshots it names exist.
pub fn save_index(root: &Path, file: &VersionsFile) -> Result<(), CommandError> {
    let folder = dir(root, &file.document_id);
    let mut json = serde_json::to_string_pretty(file).map_err(CommandError::io)?;
    json.push('\n');
    fs::create_dir_all(&folder).map_err(CommandError::io)?;
    write_atomic(&folder.join(INDEX), json.as_bytes())
        .map_err(|e| CommandError::io(format!("could not save the version index: {e}")))
}

/// Writes the snapshot of `version` once. Bytes already there under the same name must be identical.
pub fn store_snapshot(
    root: &Path,
    document: &DocumentId,
    version: &DocumentVersion,
    bytes: &[u8],
) -> Result<(), CommandError> {
    let folder = dir(root, document);
    fs::create_dir_all(&folder).map_err(CommandError::io)?;
    let path = folder.join(&version.snapshot_path);
    match write_new(&path, bytes) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == IoKind::AlreadyExists => match fs::read(&path) {
            Ok(old) if old == bytes => Ok(()),
            _ => Err(CommandError::io(format!(
                "the snapshot {} already exists with other bytes",
                path.display()
            ))),
        },
        Err(e) => Err(CommandError::io(format!("could not save a snapshot: {e}"))),
    }
}

/// The exact bytes of a stored version. Fails `io` if the snapshot is missing or no longer matches its hash.
pub fn read_snapshot(
    root: &Path,
    document: &DocumentId,
    version: &DocumentVersion,
) -> Result<Vec<u8>, CommandError> {
    let path = dir(root, document).join(&version.snapshot_path);
    let bytes = fs::read(&path).map_err(|e| {
        CommandError::io(format!("cannot read the snapshot {}: {e}", path.display()))
    })?;
    if sha256_hex(&bytes) != version.content_hash {
        return Err(CommandError::io(format!(
            "the snapshot {} does not match its recorded hash",
            path.display()
        )));
    }
    Ok(bytes)
}

fn read_working(root: &Path, relative_path: &str) -> Result<Vec<u8>, CommandError> {
    let path = paths::resolve_in_root(root, relative_path)?;
    if fs::metadata(&path).map_err(CommandError::io)?.len() > MAX_BYTES {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "file is larger than 10 MiB",
        ));
    }
    fs::read(&path).map_err(CommandError::io)
}

fn round_id(n: usize) -> Result<RoundId, CommandError> {
    RoundId::try_from(format!("rnd_{n:04}")).map_err(invalid)
}

/// Adds the bytes as the newest version and makes it active (D3). If a version already has these bytes, that one
/// becomes active instead and nothing is added. The bool says whether a version was added. Writes nothing.
pub fn add_version(
    file: &mut VersionsFile,
    bytes: &[u8],
    origin: VersionOrigin,
    now: &str,
) -> Result<(DocumentVersion, bool), CommandError> {
    let hash = sha256_hex(bytes);
    if let Some(v) = file.versions.iter().find(|v| v.content_hash == hash) {
        file.active_version_id = v.id.clone();
        return Ok((v.clone(), false));
    }
    let number = file
        .versions
        .iter()
        .map(|v| v.version_number)
        .max()
        .unwrap_or(0)
        + 1;
    let version = DocumentVersion {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        id: VersionId::try_from(format!("ver_{}", &hash[..16])).map_err(invalid)?,
        document_id: file.document_id.clone(),
        version_number: number,
        snapshot_path: format!("v{number:04}-{}.md", &hash[..8]),
        content_hash: hash,
        created_at: now.to_string(),
        origin,
    };
    file.active_version_id = version.id.clone();
    file.versions.push(version.clone());
    Ok((version, true))
}

/// Completes the open round and opens a new one on the active version (D3, F4 import). Returns the new round's id.
pub fn start_round(file: &mut VersionsFile, now: &str) -> Result<RoundId, CommandError> {
    for r in file
        .rounds
        .iter_mut()
        .filter(|r| r.state == RoundState::Open)
    {
        r.state = RoundState::Completed;
        r.completed_at = Some(now.to_string());
    }
    let id = round_id(file.rounds.len() + 1)?;
    file.rounds.push(ReviewRound {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        id: id.clone(),
        document_version_id: file.active_version_id.clone(),
        state: RoundState::Open,
        created_at: now.to_string(),
        completed_at: None,
    });
    Ok(id)
}

/// The round that is open now, where new comments go (D8).
pub fn open_round(file: &VersionsFile) -> Result<&ReviewRound, CommandError> {
    file.rounds
        .iter()
        .rev()
        .find(|r| r.state == RoundState::Open)
        .ok_or_else(|| CommandError::io("the version index has no open review round"))
}

fn version_number(file: &VersionsFile, id: &VersionId) -> u32 {
    file.versions
        .iter()
        .find(|v| &v.id == id)
        .map_or(0, |v| v.version_number)
}

/// The round a version belongs to: the latest round that started at or before it (D3).
pub fn round_of<'a>(
    file: &'a VersionsFile,
    version: &DocumentVersion,
) -> Result<&'a ReviewRound, CommandError> {
    file.rounds
        .iter()
        .filter(|r| version_number(file, &r.document_version_id) <= version.version_number)
        .max_by_key(|r| version_number(file, &r.document_version_id))
        .ok_or_else(|| CommandError::io("a version belongs to no review round"))
}

/// The index of a project document, made if there is none (D5). With an index it changes nothing. The first version
/// is the file as it is now, with round `rnd_0001`, which is the round earlier comments already name.
pub fn ensure(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    now: &str,
) -> Result<VersionsFile, CommandError> {
    let _g = locked()?;
    ensure_locked(root, project, relative_path, now)
}

fn ensure_locked(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    now: &str,
) -> Result<VersionsFile, CommandError> {
    let document = project_document_id(project, relative_path)?;
    if let Some(file) = load(root, &document)? {
        return Ok(file);
    }
    let bytes = read_working(root, relative_path)?;
    let mut file = VersionsFile {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        document_id: document.clone(),
        // Replaced by `add_version` below, which makes the first version active.
        active_version_id: VersionId::try_from("ver_pending".to_string()).map_err(invalid)?,
        versions: vec![],
        rounds: vec![],
    };
    let (version, _) = add_version(&mut file, &bytes, VersionOrigin::Added, now)?;
    file.rounds.push(ReviewRound {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        id: round_id(1)?,
        document_version_id: version.id.clone(),
        state: RoundState::Open,
        created_at: now.to_string(),
        completed_at: None,
    });
    store_snapshot(root, &document, &version, &bytes)?;
    save_index(root, &file)?;
    Ok(file)
}

/// The index of a project document if it has one. Never makes one.
pub fn read(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
) -> Result<Option<VersionsFile>, CommandError> {
    let _g = locked()?;
    load(root, &project_document_id(project, relative_path)?)
}

/// Makes the file on disk a version if it differs from the active one, before an export or an import (D4). Returns the
/// index and the version that now describes the file.
pub fn pin_working(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    now: &str,
) -> Result<(VersionsFile, DocumentVersion), CommandError> {
    let _g = locked()?;
    let mut file = ensure_locked(root, project, relative_path, now)?;
    let bytes = read_working(root, relative_path)?;
    let before = file.active_version_id.clone();
    let (version, added) = add_version(&mut file, &bytes, VersionOrigin::Pinned, now)?;
    if added {
        store_snapshot(root, &file.document_id, &version, &bytes)?;
    }
    if file.active_version_id != before {
        save_index(root, &file)?;
    }
    Ok((file, version))
}

/// One version as the history list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionRow {
    #[serde(flatten)]
    pub version: DocumentVersion,
    pub round_id: RoundId,
    /// How many comments the version's round holds (pinned versions in one round share the number).
    pub comments: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionsView {
    pub versions: Vec<VersionRow>,
    pub rounds: Vec<ReviewRound>,
    pub active_version_id: VersionId,
    /// The file on disk is not the active version's bytes.
    pub working_differs: bool,
}

/// The history of a document (D7). `comments` counts the comments of a round.
pub fn view(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    now: &str,
    comments: impl Fn(&RoundId) -> Result<usize, CommandError>,
) -> Result<VersionsView, CommandError> {
    let file = ensure(root, project, relative_path, now)?;
    let working = sha256_hex(&read_working(root, relative_path)?);
    let active = file
        .versions
        .iter()
        .find(|v| v.id == file.active_version_id)
        .ok_or_else(|| CommandError::io("the version index names a version it does not have"))?;
    let mut rows = Vec::new();
    for v in &file.versions {
        let round = round_of(&file, v)?;
        rows.push(VersionRow {
            version: v.clone(),
            round_id: round.id.clone(),
            comments: comments(&round.id)?,
        });
    }
    Ok(VersionsView {
        working_differs: working != active.content_hash,
        active_version_id: file.active_version_id.clone(),
        rounds: file.rounds.clone(),
        versions: rows,
    })
}

/// A stored version, its round and its exact bytes (D7). Fails `invalid` for an id the document does not have.
pub fn version_bytes(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
    version_id: &VersionId,
    now: &str,
) -> Result<(DocumentVersion, ReviewRound, Vec<u8>), CommandError> {
    let file = ensure(root, project, relative_path, now)?;
    let version = file
        .versions
        .iter()
        .find(|v| &v.id == version_id)
        .ok_or_else(|| invalid(format!("no version {}", id_of(version_id))))?;
    let round = round_of(&file, version)?.clone();
    let bytes = read_snapshot(root, &file.document_id, version)?;
    Ok((version.clone(), round, bytes))
}
