use crate::document::{
    document_from_bytes, open_in_project, open_path, AppState, CommandError, DocStatus, ErrorKind,
    OpenedDocument, ProjectContext, Scope,
};
use crate::domain::entities::Annotation;
use crate::domain::entities::DocumentVersion;
use crate::domain::entities::{
    DocumentId, ExportFormat, ExportId, ExportSnapshot, ProjectId, ReviewRound, RoundId, VersionId,
};
use crate::domain::project::DraftFile;
use crate::export::{self, Exclusion, ExportPreview, ExportScope};
use crate::feedback::{build_feedback, FeedbackInput};
use crate::import::{self, ImportCandidate, Pending};
use crate::markdown::{resolve_anchor, ResolvedAnchor};
use crate::package;
use crate::project::backup::Backups;
use crate::project::drafts::Drafts;
use crate::project::service::clean_name;
use crate::project::versions::{self, VersionsView};
use crate::project::{LibraryItem, ProjectView, Projects};
use crate::store::annotations::{now_rfc3339, quick_round};
use crate::store::{AnnotationView, Store};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

/// Shows a native open dialog and opens the chosen file. `None` means the user cancelled (F2 spec D1).
// Async so the blocking dialog does not run on the main thread.
#[tauri::command]
pub async fn open_markdown(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<OpenedDocument>, CommandError> {
    let picked = app
        .dialog()
        .file()
        .add_filter("Markdown", &["md", "markdown"])
        .blocking_pick_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| CommandError::new(ErrorKind::Io, e.to_string()))?;
    let doc = open_path(&path)?;
    state.set(doc.clone())?;
    Ok(Some(doc))
}

/// Saves the editor's text over the active file unless the file changed on disk since `expected_hash` (F3 spec D21).
#[tauri::command]
pub fn save_document(
    state: State<'_, AppState>,
    backups: State<'_, Backups>,
    text: String,
    expected_hash: String,
) -> Result<OpenedDocument, CommandError> {
    state.save(&text, &expected_hash, &backups, &now_rfc3339())
}

/// Keeps the user's unsaved text as a backup before they load the disk version (F3 spec D25).
#[tauri::command]
pub fn backup_text(
    state: State<'_, AppState>,
    backups: State<'_, Backups>,
    text: String,
) -> Result<(), CommandError> {
    state.backup_text(&text, &backups, &now_rfc3339())
}

/// Whether the active file still has the bytes that were read (F3 spec D24). Called on window focus and before a save.
#[tauri::command]
pub fn check_document(state: State<'_, AppState>) -> Result<DocStatus, CommandError> {
    state.check()
}

#[tauri::command]
pub fn save_draft(
    state: State<'_, AppState>,
    drafts: State<'_, Drafts>,
    document_id: DocumentId,
    text: String,
    base_hash: String,
) -> Result<(), CommandError> {
    state.with_document(&document_id, |doc, scope| {
        drafts.save(scope, &doc.document_id, &text, &base_hash, &now_rfc3339())
    })?
}

#[tauri::command]
pub fn read_draft(
    state: State<'_, AppState>,
    drafts: State<'_, Drafts>,
    document_id: DocumentId,
) -> Result<Option<DraftFile>, CommandError> {
    state.with_document(&document_id, |doc, scope| {
        drafts.read(scope, &doc.document_id)
    })?
}

#[tauri::command]
pub fn clear_draft(
    state: State<'_, AppState>,
    drafts: State<'_, Drafts>,
    document_id: DocumentId,
) -> Result<(), CommandError> {
    state.with_document(&document_id, |doc, scope| {
        drafts.clear(scope, &doc.document_id)
    })?
}

/// Maps a rendered-text selection to the open document's source (F2 spec D5).
#[tauri::command]
pub fn resolve_selection(
    state: State<'_, AppState>,
    selected: String,
    prefix: String,
    suffix: String,
) -> Result<ResolvedAnchor, CommandError> {
    state.with_open(|doc| resolve_anchor(&doc.source, &selected, &prefix, &suffix))
}

/// Saves a comment on a selection of the open document. Rust resolves the selection itself and refuses anything but
/// one exact match (F2 spec D19).
#[tauri::command]
pub fn create_annotation(
    state: State<'_, AppState>,
    store: State<'_, Store>,
    selected: String,
    prefix: String,
    suffix: String,
    text: String,
) -> Result<Annotation, CommandError> {
    state.with_active(|doc, scope| {
        let round = open_round_id(scope)?;
        store.for_scope(scope).create_in(
            doc,
            &round,
            &selected,
            &prefix,
            &suffix,
            &text,
            &now_rfc3339(),
        )
    })?
}

#[tauri::command]
pub fn list_annotations(
    state: State<'_, AppState>,
    store: State<'_, Store>,
) -> Result<Vec<AnnotationView>, CommandError> {
    state.with_active(|doc, scope| {
        let round = open_round_id(scope)?;
        store.for_scope(scope).list_in(doc, &round)
    })?
}

#[tauri::command]
pub fn update_annotation(
    state: State<'_, AppState>,
    store: State<'_, Store>,
    id: String,
    text: String,
) -> Result<Annotation, CommandError> {
    state.with_active(|doc, scope| {
        store
            .for_scope(scope)
            .update(doc, &id, &text, &now_rfc3339())
    })?
}

#[tauri::command]
pub fn delete_annotation(
    state: State<'_, AppState>,
    store: State<'_, Store>,
    id: String,
) -> Result<(), CommandError> {
    state.with_active(|doc, scope| store.for_scope(scope).delete(doc, &id))?
}

/// The exact prompt the export panel shows and copies (F2 spec D25).
#[tauri::command]
pub fn generate_feedback(
    state: State<'_, AppState>,
    store: State<'_, Store>,
) -> Result<String, CommandError> {
    state.with_active(|doc, scope| {
        let round = open_round_id(scope)?;
        let annotations = store.for_scope(scope).list_in(doc, &round)?;
        Ok(build_feedback(&FeedbackInput {
            name: &doc.name,
            version_id: &String::from(doc.version_id.clone()),
            source_hash: &doc.source_hash,
            source: &doc.source,
            annotations: &annotations,
        }))
    })?
}

/// The round new comments go to and lists show: the open round of a project document, or the one round of a Quick
/// Open file (F4 spec D8).
fn open_round_id(scope: &Scope) -> Result<RoundId, CommandError> {
    match scope {
        Scope::QuickOpen => Ok(quick_round()),
        Scope::Project {
            id,
            root,
            relative_path,
        } => {
            let file = versions::ensure(root, id, relative_path, &now_rfc3339())?;
            Ok(versions::open_round(&file)?.id.clone())
        }
    }
}

fn to_error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorKind::Io, e.to_string())
}

/// Makes the project the current one, so project documents can be opened and added.
fn enter(state: &AppState, view: &ProjectView) -> Result<(), CommandError> {
    state.set_project(Some(ProjectContext {
        id: view.id.clone(),
        root: view.root_path.clone().into(),
    }))
}

/// Shows a native folder dialog and makes a project there. `None` means the user cancelled (F3 spec D5).
#[tauri::command]
pub async fn create_project(
    app: AppHandle,
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    name: String,
) -> Result<Option<ProjectView>, CommandError> {
    clean_name(&name)?; // refuse a bad name before showing a dialog
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(to_error)?;
    let view = projects.create(&folder, &name, &now_rfc3339())?;
    enter(&state, &view)?;
    Ok(Some(view))
}

/// Shows a native folder dialog and opens the project in it. `None` means the user cancelled.
#[tauri::command]
pub async fn open_project(
    app: AppHandle,
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
) -> Result<Option<ProjectView>, CommandError> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(to_error)?;
    let view = projects.open(&folder, &now_rfc3339())?;
    enter(&state, &view)?;
    Ok(Some(view))
}

#[tauri::command]
pub fn open_project_at(
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    project_id: ProjectId,
) -> Result<ProjectView, CommandError> {
    let view = projects.open_at(&project_id, &now_rfc3339())?;
    enter(&state, &view)?;
    Ok(view)
}

#[tauri::command]
pub fn list_library(projects: State<'_, Projects>) -> Result<Vec<LibraryItem>, CommandError> {
    projects.list()
}

#[tauri::command]
pub fn rename_project(
    projects: State<'_, Projects>,
    project_id: ProjectId,
    name: String,
) -> Result<ProjectView, CommandError> {
    projects.rename(&project_id, &name, &now_rfc3339())
}

/// Forgets a project in the library. Never deletes anything on disk (F3 spec D8).
#[tauri::command]
pub fn remove_from_library(
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    project_id: ProjectId,
) -> Result<(), CommandError> {
    projects.remove(&project_id)?;
    state.leave_project(&project_id)
}

/// Shows a native file dialog and copies the chosen Markdown file into the current project. `None` means cancelled.
#[tauri::command]
pub async fn add_document(
    app: AppHandle,
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
) -> Result<Option<ProjectView>, CommandError> {
    let project = state.project()?;
    let picked = app
        .dialog()
        .file()
        .add_filter("Markdown", &["md"])
        .blocking_pick_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let source = picked.into_path().map_err(to_error)?;
    Ok(Some(projects.add_document(
        &project.root,
        &source,
        &now_rfc3339(),
    )?))
}

/// Reads a project document fresh from disk and makes it the active one (F3 spec D14).
#[tauri::command]
pub fn open_project_document(
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    relative_path: String,
) -> Result<OpenedDocument, CommandError> {
    let project = state.project()?;
    if !projects.has_document(&project.root, &relative_path)? {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            format!("\"{relative_path}\" is not a document of this project"),
        ));
    }
    let doc = open_in_project(&project.root, &project.id, &relative_path)?;
    versions::ensure(&project.root, &project.id, &relative_path, &now_rfc3339())?;
    state.set_in(
        doc.clone(),
        Scope::Project {
            id: project.id,
            root: project.root,
            relative_path,
        },
    )?;
    Ok(doc)
}

/// An older version of the active project document, shown read-only (F4 spec D7).
#[derive(serde::Serialize)]
pub struct VersionView {
    pub version: DocumentVersion,
    pub round: ReviewRound,
    pub doc: OpenedDocument,
    /// The comments of the version's round, resolved against this snapshot's text.
    pub annotations: Vec<AnnotationView>,
}

/// The versions of the active project document and where its working text stands.
#[tauri::command]
pub fn list_versions(
    state: State<'_, AppState>,
    store: State<'_, Store>,
    document_id: DocumentId,
) -> Result<VersionsView, CommandError> {
    state.with_document(&document_id, |doc, scope| {
        let (id, root, relative_path) = versions::project_scope(scope)?;
        let comments = store.for_scope(scope);
        versions::view(root, id, relative_path, &now_rfc3339(), |round| {
            comments.count_in(doc, round)
        })
    })?
}

/// Reads one stored version with its round's comments. Never changes the active document and never writes a file
/// except an index that did not exist yet.
#[tauri::command]
pub fn read_version(
    state: State<'_, AppState>,
    store: State<'_, Store>,
    document_id: DocumentId,
    version_id: VersionId,
) -> Result<VersionView, CommandError> {
    state.with_document(&document_id, |doc, scope| {
        let (id, root, relative_path) = versions::project_scope(scope)?;
        let (version, round, bytes) =
            versions::version_bytes(root, id, relative_path, &version_id, &now_rfc3339())?;
        let snapshot = document_from_bytes(
            doc.name.clone(),
            root.join(".review-workspace")
                .join("versions")
                .join(&version.snapshot_path)
                .to_string_lossy()
                .into_owned(),
            doc.document_id.clone(),
            bytes,
        )?;
        let annotations = store.for_scope(scope).list_in(&snapshot, &round.id)?;
        Ok(VersionView {
            version,
            round,
            doc: snapshot,
            annotations,
        })
    })?
}

/// Runs `f` for an export of the current project. The open document is named for scope `document` only, and a Quick
/// Open file has no project export (F4 spec D10).
fn with_export<T>(
    state: &AppState,
    projects: &Projects,
    scope: ExportScope,
    document_ids: &[DocumentId],
    excluded: &[Exclusion],
    f: impl FnOnce(&export::ProjectRef, &export::Request) -> Result<T, CommandError>,
) -> Result<T, CommandError> {
    let active = state.with_active(|_, scope| match scope {
        Scope::Project { relative_path, .. } => Some(relative_path.clone()),
        Scope::QuickOpen => None,
    });
    let quick_open = matches!(active, Ok(None));
    if quick_open {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            "a Quick Open file has no project to export from",
        ));
    }
    let project = state.project()?;
    let view = projects.view_of(&project.root)?;
    f(
        &export::ProjectRef {
            root: &project.root,
            id: &project.id,
            name: &view.name,
            documents: &view.documents,
        },
        &export::Request {
            scope,
            document_ids,
            active: active.ok().flatten().as_deref(),
            excluded,
        },
    )
}

/// The prompt, its documents, warnings and size for an export, without copying anything (F4 spec D13).
#[tauri::command]
pub fn preview_export(
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    store: State<'_, Store>,
    scope: ExportScope,
    document_ids: Vec<DocumentId>,
    excluded: Vec<Exclusion>,
) -> Result<ExportPreview, CommandError> {
    with_export(
        &state,
        &projects,
        scope,
        &document_ids,
        &excluded,
        |p, r| Ok(export::preview(p, &store, r, &now_rfc3339())?.preview),
    )
}

/// Records the export the user just copied or saved (F4 spec D14). `export_id` is the one the preview showed.
#[tauri::command]
pub fn record_export(
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    store: State<'_, Store>,
    scope: ExportScope,
    document_ids: Vec<DocumentId>,
    excluded: Vec<Exclusion>,
    export_id: ExportId,
) -> Result<ExportSnapshot, CommandError> {
    with_export(
        &state,
        &projects,
        scope,
        &document_ids,
        &excluded,
        |p, r| {
            export::record(
                p,
                &store,
                r,
                &export_id,
                ExportFormat::Prompt,
                None,
                &now_rfc3339(),
            )
        },
    )
}

/// Saves the previewed export as a review package, where the user chooses (F4 spec D18). The path comes from the
/// native dialog only. A cancelled dialog writes nothing and returns `None`. Otherwise the package is built and
/// checked, written, and then recorded.
// Each argument is a field of the command the web sends, so they cannot be grouped.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn save_package(
    app: AppHandle,
    state: State<'_, AppState>,
    projects: State<'_, Projects>,
    store: State<'_, Store>,
    scope: ExportScope,
    document_ids: Vec<DocumentId>,
    excluded: Vec<Exclusion>,
    export_id: ExportId,
) -> Result<Option<ExportSnapshot>, CommandError> {
    let (name, root) = with_export(
        &state,
        &projects,
        scope,
        &document_ids,
        &excluded,
        |p, _| Ok((p.name.to_string(), p.root.to_path_buf())),
    )?;
    let folder = root
        .join(".review-workspace")
        .join("exports")
        .join(String::from(export_id.clone()));
    let mut dialog = app
        .dialog()
        .file()
        .add_filter("Review package", &["zip"])
        .set_file_name(format!("{name}-{}.zip", String::from(export_id.clone())))
        .set_directory(if folder.is_dir() { &folder } else { &root });
    dialog = dialog.set_title("Save review package");
    let Some(picked) = dialog.blocking_save_file() else {
        return Ok(None);
    };
    let mut dest = picked.into_path().map_err(to_error)?;
    if dest
        .extension()
        .is_none_or(|e| !e.eq_ignore_ascii_case("zip"))
    {
        dest.as_mut_os_string().push(".zip");
    }
    with_export(
        &state,
        &projects,
        scope,
        &document_ids,
        &excluded,
        |p, r| {
            let now = now_rfc3339();
            let built = export::preview(p, &store, r, &now)?;
            if built.preview.export_id != export_id {
                return Err(CommandError::new(
                ErrorKind::Conflict,
                "the comments or versions changed since the preview. Preview again before saving.",
            ));
            }
            let created_at =
                export::recorded_at(p.root, &export_id)?.unwrap_or_else(|| now.clone());
            package::write_package(&dest, p.root, p.id, &created_at, &built)?;
            let output = std::fs::canonicalize(&dest).ok().and_then(|d| {
                d.strip_prefix(p.root)
                    .ok()
                    .map(|r| r.to_string_lossy().into_owned())
            });
            export::record(
                p,
                &store,
                r,
                &export_id,
                ExportFormat::Package,
                output,
                &now,
            )
            .map(Some)
        },
    )
}

/// Asks the user for a revised file to import into the open document, and holds it until it is confirmed (F4 spec
/// D19). A cancelled dialog returns `None` and leaves nothing pending. The path never reaches the web.
#[tauri::command]
pub async fn pick_import(
    app: AppHandle,
    state: State<'_, AppState>,
    relative_path: String,
) -> Result<Option<ImportCandidate>, CommandError> {
    let (id, root) = state.with_active(|_, scope| match scope {
        Scope::Project {
            id,
            root,
            relative_path: open,
        } if *open == relative_path => Ok((id.clone(), root.clone())),
        _ => Err(CommandError::new(
            ErrorKind::Invalid,
            "choose a file to import into the open project document",
        )),
    })??;
    let picked = app
        .dialog()
        .file()
        .add_filter("Markdown", &["md"])
        .blocking_pick_file();
    let Some(picked) = picked else {
        state.set_pending(None)?;
        return Ok(None);
    };
    let (name, bytes) = import::read_candidate(&picked.into_path().map_err(to_error)?)?;
    let found = import::candidate(&root, &id, &relative_path, name, &bytes, &now_rfc3339())?;
    state.set_pending(Some(Pending {
        relative_path,
        hash: found.hash.clone(),
        bytes,
    }))?;
    Ok(Some(found))
}

/// Imports the file `pick_import` returned as a new version of the open document. `expected_hash` is the hash of the
/// text the user was shown, so a file that changed since is refused (F4 spec D20).
#[tauri::command]
pub fn confirm_import(
    state: State<'_, AppState>,
    backups: State<'_, Backups>,
    relative_path: String,
    candidate_hash: String,
    expected_hash: String,
) -> Result<OpenedDocument, CommandError> {
    let pending = state.pending_for(&relative_path, &candidate_hash)?;
    let saved = state.import_active(
        &relative_path,
        &pending.bytes,
        &expected_hash,
        &backups,
        &now_rfc3339(),
    )?;
    state.set_pending(None)?;
    Ok(saved)
}
