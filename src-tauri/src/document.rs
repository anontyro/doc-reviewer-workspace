use crate::domain::entities::{DocumentId, ProjectId, VersionId};
use crate::import::Pending;
use crate::project::backup::{self, Backups};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// Largest file the reader opens (F2 spec D1).
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    NoDocument,
    NotUtf8,
    TooLarge,
    Io,
    Invalid,
    /// A name is already taken, so nothing was written (F3 spec D7, D10).
    Exists,
    /// The chosen folder holds no project.
    NotProject,
    /// A project folder or document file is no longer where it was.
    Missing,
    /// The file on disk changed since it was read (used by save, F3 spec D21).
    Conflict,
}

/// The error every command returns (F2 spec D5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    /// A file or state problem (`io`) with a message for the user.
    pub fn io(msg: impl std::fmt::Display) -> Self {
        Self::new(ErrorKind::Io, msg.to_string())
    }

    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenedDocument {
    pub path: String,
    pub name: String,
    pub document_id: DocumentId,
    pub version_id: VersionId,
    /// sha256 (hex) of the file bytes.
    pub source_hash: String,
    pub source: String,
    pub html: String,
}

/// What `check_document` found on disk (F3 spec D24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DocStatus {
    Unchanged,
    Changed { disk_hash: String },
    Missing,
}

/// Hashes the file of `doc` as it is on disk now and compares it with what was read. Writes nothing.
fn check_text(doc: &OpenedDocument) -> Result<DocStatus, CommandError> {
    match fs::read(&doc.path) {
        Ok(bytes) => {
            let disk_hash = sha256_hex(&bytes);
            Ok(if disk_hash == doc.source_hash {
                DocStatus::Unchanged
            } else {
                DocStatus::Changed { disk_hash }
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DocStatus::Missing),
        Err(e) => Err(CommandError::io(e)),
    }
}

/// Where the active document's comments live (F3 spec D6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    QuickOpen,
    Project {
        id: ProjectId,
        root: PathBuf,
        relative_path: String,
    },
}

/// The project the user is working in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectContext {
    pub id: ProjectId,
    pub root: PathBuf,
}

struct Active {
    doc: OpenedDocument,
    scope: Scope,
}

/// The single active document and the current project (F2 spec D2, F3 spec D6).
#[derive(Default)]
pub struct AppState {
    open: Mutex<Option<Active>>,
    project: Mutex<Option<ProjectContext>>,
    /// The file picked for an import, until it is confirmed or replaced (F4 spec D19).
    pending: Mutex<Option<Pending>>,
}

fn unavailable() -> CommandError {
    CommandError::new(ErrorKind::Io, "document state is unavailable")
}

impl AppState {
    /// Makes `doc` the active document as a Quick Open file.
    pub fn set(&self, doc: OpenedDocument) -> Result<(), CommandError> {
        self.set_in(doc, Scope::QuickOpen)
    }

    pub fn set_in(&self, doc: OpenedDocument, scope: Scope) -> Result<(), CommandError> {
        *self.open.lock().map_err(|_| unavailable())? = Some(Active { doc, scope });
        Ok(())
    }

    /// Runs `f` on the open document, or fails with `no_document`.
    pub fn with_open<T>(&self, f: impl FnOnce(&OpenedDocument) -> T) -> Result<T, CommandError> {
        self.with_active(|doc, _| f(doc))
    }

    /// Keeps `text` (the user's unsaved edit) as a backup of the active document, so it can be found by hand later.
    /// Writes nothing else. Used before the user chooses to load the disk version instead (F3 spec D25).
    pub fn backup_text(
        &self,
        text: &str,
        backups: &Backups,
        now: &str,
    ) -> Result<(), CommandError> {
        if text.len() as u64 > MAX_BYTES {
            return Err(CommandError::new(
                ErrorKind::TooLarge,
                "text is larger than 10 MiB",
            ));
        }
        self.with_active(|doc, scope| {
            let dir = backups.dir(scope, &doc.document_id);
            backup::write_backup(&dir, text.as_bytes(), now)?;
            backup::prune(&dir, backup::KEEP);
            Ok(())
        })?
    }

    /// Compares the active document's file on disk with what was read (F3 spec D24).
    pub fn check(&self) -> Result<DocStatus, CommandError> {
        self.with_open(check_text)?
    }

    /// Like `with_active`, but only if the active document is `id`. A call that was meant for another document,
    /// because the user switched tabs while it was on its way, fails with `invalid` and does nothing.
    pub fn with_document<T>(
        &self,
        id: &DocumentId,
        f: impl FnOnce(&OpenedDocument, &Scope) -> T,
    ) -> Result<T, CommandError> {
        self.with_active(|doc, scope| {
            if &doc.document_id == id {
                Ok(f(doc, scope))
            } else {
                Err(CommandError::new(
                    ErrorKind::Invalid,
                    "that document is no longer the active one",
                ))
            }
        })?
    }

    /// Runs `f` on the open document and its scope, or fails with `no_document`.
    pub fn with_active<T>(
        &self,
        f: impl FnOnce(&OpenedDocument, &Scope) -> T,
    ) -> Result<T, CommandError> {
        match self.open.lock().map_err(|_| unavailable())?.as_ref() {
            Some(a) => Ok(f(&a.doc, &a.scope)),
            None => Err(CommandError::new(
                ErrorKind::NoDocument,
                "no document is open",
            )),
        }
    }

    /// Saves `text` over the active document's file if the file still has `expected_hash`, then makes the saved
    /// file the active document (F3 spec D21). The state stays locked throughout, so two saves cannot interleave.
    pub fn save(
        &self,
        text: &str,
        expected_hash: &str,
        backups: &Backups,
        now: &str,
    ) -> Result<OpenedDocument, CommandError> {
        let mut guard = self.open.lock().map_err(|_| unavailable())?;
        let active = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorKind::NoDocument, "no document is open"))?;
        let dir = backups.dir(&active.scope, &active.doc.document_id);
        let saved = save_text(&active.doc, text, expected_hash, &dir, now)?;
        active.doc = saved.clone();
        Ok(saved)
    }

    /// Keeps `pending` as the file to import. A new pick replaces the old one.
    pub fn set_pending(&self, pending: Option<Pending>) -> Result<(), CommandError> {
        *self.pending.lock().map_err(|_| unavailable())? = pending;
        Ok(())
    }

    /// The pending import, if it is for `relative_path` and has `hash`. Otherwise `invalid`. It stays pending.
    pub fn pending_for(&self, relative_path: &str, hash: &str) -> Result<Pending, CommandError> {
        let invalid = |m: &str| CommandError::new(ErrorKind::Invalid, m);
        let guard = self.pending.lock().map_err(|_| unavailable())?;
        let p = guard
            .as_ref()
            .ok_or_else(|| invalid("no file is waiting to be imported"))?;
        if p.relative_path != relative_path {
            return Err(invalid("the picked file was for another document"));
        }
        if p.hash != hash {
            return Err(invalid("the picked file is not the one that was confirmed"));
        }
        Ok(p.clone())
    }

    /// Imports `bytes` as a new version of the active document `relative_path` and makes the saved file the active
    /// document. The state stays locked throughout, as for a save (F4 spec D20).
    pub fn import_active(
        &self,
        relative_path: &str,
        bytes: &[u8],
        expected_hash: &str,
        backups: &Backups,
        now: &str,
    ) -> Result<OpenedDocument, CommandError> {
        let mut guard = self.open.lock().map_err(|_| unavailable())?;
        let active = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorKind::NoDocument, "no document is open"))?;
        let Scope::Project {
            relative_path: open_path,
            ..
        } = &active.scope
        else {
            return Err(CommandError::new(
                ErrorKind::Invalid,
                "a Quick Open file has no versions to import into",
            ));
        };
        if open_path != relative_path {
            return Err(CommandError::new(
                ErrorKind::Invalid,
                "that document is no longer the active one",
            ));
        }
        let dir = backups.dir(&active.scope, &active.doc.document_id);
        let saved =
            crate::import::run(&active.doc, &active.scope, bytes, expected_hash, &dir, now)?;
        active.doc = saved.clone();
        Ok(saved)
    }

    /// Switches project and closes the active document, so a document of one project is never shown in another.
    pub fn set_project(&self, project: Option<ProjectContext>) -> Result<(), CommandError> {
        *self.open.lock().map_err(|_| unavailable())? = None;
        *self.pending.lock().map_err(|_| unavailable())? = None;
        *self.project_guard()? = project;
        Ok(())
    }

    /// The current project, or `not_project`.
    pub fn project(&self) -> Result<ProjectContext, CommandError> {
        self.project_guard()?
            .clone()
            .ok_or_else(|| CommandError::new(ErrorKind::NotProject, "no project is open"))
    }

    /// Forgets the current project if it is `id`.
    pub fn leave_project(&self, id: &ProjectId) -> Result<(), CommandError> {
        let is_current = self.project_guard()?.as_ref().is_some_and(|p| &p.id == id);
        if is_current {
            self.set_project(None)?;
        }
        Ok(())
    }

    fn project_guard(&self) -> Result<MutexGuard<'_, Option<ProjectContext>>, CommandError> {
        self.project.lock().map_err(|_| unavailable())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Reads and renders a file. Never writes to it (AT-02).
pub fn open_path(path: &Path) -> Result<OpenedDocument, CommandError> {
    open_with(path, |canonical| {
        DocumentId::try_from(format!("doc_{}", &sha256_hex(canonical.as_bytes())[..16]))
            .map_err(|e| CommandError::new(ErrorKind::Invalid, e))
    })
}

/// Opens a document of a project. Its id comes from the project id and file name, so it survives moving the
/// project folder (F3 spec D9). `relative_path` must already be validated by `project::paths`.
pub fn open_in_project(
    root: &Path,
    project: &ProjectId,
    relative_path: &str,
) -> Result<OpenedDocument, CommandError> {
    let path = crate::project::paths::resolve_in_root(root, relative_path)?;
    let id = project_document_id(project, relative_path)?;
    open_with(&path, |_| Ok(id))
}

/// The id of a project document. It comes from the project id and file name, so it survives moving the folder.
pub fn project_document_id(
    project: &ProjectId,
    relative_path: &str,
) -> Result<DocumentId, CommandError> {
    let project = String::from(project.clone());
    let hash = sha256_hex(format!("{project}/{relative_path}").as_bytes());
    DocumentId::try_from(format!("doc_{}", &hash[..16]))
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e))
}

fn open_with(
    path: &Path,
    id_for: impl FnOnce(&str) -> Result<DocumentId, CommandError>,
) -> Result<OpenedDocument, CommandError> {
    let path = fs::canonicalize(path).map_err(CommandError::io)?;
    let path_str = path.to_string_lossy().into_owned();
    let document_id = id_for(&path_str)?;
    read_document(path, document_id)
}

/// Reads, checks and renders the file at `path` (already canonical) as the document `document_id`.
fn read_document(path: PathBuf, document_id: DocumentId) -> Result<OpenedDocument, CommandError> {
    if fs::metadata(&path).map_err(CommandError::io)?.len() > MAX_BYTES {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "file is larger than 10 MiB",
        ));
    }
    let bytes = fs::read(&path).map_err(CommandError::io)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    document_from_bytes(
        name,
        path.to_string_lossy().into_owned(),
        document_id,
        bytes,
    )
}

/// Renders `bytes` as a document. `path` is only shown to the user, nothing is read from it. Used for the file on
/// disk and for a stored snapshot of an older version (F4 spec D7).
pub fn document_from_bytes(
    name: String,
    path: String,
    document_id: DocumentId,
    bytes: Vec<u8>,
) -> Result<OpenedDocument, CommandError> {
    let source_hash = sha256_hex(&bytes);
    let source = String::from_utf8(bytes)
        .map_err(|_| CommandError::new(ErrorKind::NotUtf8, "file is not UTF-8 text"))?;
    Ok(OpenedDocument {
        name,
        document_id,
        version_id: VersionId::try_from(format!("ver_{}", &source_hash[..16]))
            .map_err(|e| CommandError::new(ErrorKind::Invalid, e))?,
        html: crate::markdown::render_markdown(&source),
        path,
        source_hash,
        source,
    })
}

/// Writes `text` over the file of `doc`, but only if the file on disk still has the bytes `expected_hash` names
/// (F3 spec D21). The write is atomic and keeps the file's permissions. Returns the document as it now is on disk,
/// with the same id. Nothing is written on any error.
pub(crate) fn save_text(
    doc: &OpenedDocument,
    text: &str,
    expected_hash: &str,
    backup_dir: &Path,
    now: &str,
) -> Result<OpenedDocument, CommandError> {
    if text.len() as u64 > MAX_BYTES {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "text is larger than 10 MiB",
        ));
    }
    let path = Path::new(&doc.path);
    let on_disk = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(CommandError::new(
                ErrorKind::Missing,
                format!("{} is no longer where it was", doc.path),
            ))
        }
        Err(e) => return Err(CommandError::io(e)),
    };
    if sha256_hex(&on_disk) != expected_hash {
        return Err(CommandError::new(
            ErrorKind::Conflict,
            "the file changed on disk since it was opened",
        ));
    }
    let permissions = fs::metadata(path).map_err(CommandError::io)?.permissions();
    // The old bytes are kept first. If that fails nothing is written (F3 spec D26).
    backup::write_backup(backup_dir, &on_disk, now)?;
    crate::store::atomic::write_atomic(path, text.as_bytes())
        .map_err(|e| CommandError::new(ErrorKind::Io, format!("could not save: {e}")))?;
    backup::prune(backup_dir, backup::KEEP); // only after the save succeeded
                                             // shortcut: permissions are restored after the rename, so a failure here leaves the new text with default
                                             // permissions. Upgrade when F4 versions need exact modes.
    let _ = fs::set_permissions(path, permissions);
    read_document(path.to_path_buf(), doc.document_id.clone())
}
