//! One prompt for one or many documents of a project, its preview and its record (F4 spec D10 to D14).
use crate::document::{
    open_in_project, project_document_id, sha256_hex, CommandError, ErrorKind, Scope,
};
use crate::domain::entities::{
    AnnotationId, DocumentId, DocumentVersion, ExportFormat, ExportId, ExportSnapshot, ProjectId,
    VersionId,
};
use crate::domain::schema_version::CURRENT_SCHEMA_VERSION;
use crate::feedback::{comment_sections, open_sorted, warning_lines};
use crate::project::versions;
use crate::project::DocumentEntry;
use crate::store::atomic::{read_versioned_json, write_new};
use crate::store::{AnnotationView, Store};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

/// What an export covers (D10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportScope {
    /// The open document.
    Document,
    /// The documents named in the request.
    Selected,
    /// Every added document.
    Project,
}

/// A comment left out of this export. Ids repeat between documents, so the document is named too. Never stored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Exclusion {
    pub document_id: DocumentId,
    pub annotation_id: AnnotationId,
}

/// The project an export is made from.
pub struct ProjectRef<'a> {
    pub root: &'a Path,
    pub id: &'a ProjectId,
    pub name: &'a str,
    /// In project order.
    pub documents: &'a [DocumentEntry],
}

pub struct Request<'a> {
    pub scope: ExportScope,
    /// Used by `Selected` only.
    pub document_ids: &'a [DocumentId],
    /// File name of the open document, for `Document`. None for a Quick Open file or no document.
    pub active: Option<&'a str>,
    pub excluded: &'a [Exclusion],
}

/// An open comment the export could include. Left-out ones are listed too, so the user can put them back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub annotation_id: AnnotationId,
    pub quote: String,
    pub text: String,
    pub included: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviewDocument {
    pub document_id: DocumentId,
    pub name: String,
    pub version_number: u32,
    pub comments: usize,
    pub candidates: Vec<Candidate>,
    pub warnings: Vec<String>,
}

/// What the preview panel shows (D13). `prompt` is exactly what Copy puts on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportPreview {
    pub export_id: ExportId,
    pub prompt: String,
    pub documents: Vec<PreviewDocument>,
    pub action_count: usize,
    pub warnings: Vec<String>,
    pub bytes: usize,
    /// `ceil(characters / 4)`. A rough guide, not a count from any model.
    pub token_estimate: usize,
}

/// One included document as it went into the prompt.
#[derive(Debug)]
pub struct BuiltDoc {
    pub relative_path: String,
    pub version: DocumentVersion,
    pub source: String,
    /// The included open comments, in prompt order.
    pub views: Vec<AnnotationView>,
}

/// A preview with what the record and the package need.
#[derive(Debug)]
pub struct Built {
    pub scope: ExportScope,
    /// False when the project has documents this export left out.
    pub whole_project: bool,
    pub documents: Vec<BuiltDoc>,
    pub preview: ExportPreview,
    pub version_refs: Vec<VersionId>,
    pub annotation_ids: Vec<AnnotationId>,
}

/// One document's part of the prompt.
pub struct Section<'a> {
    pub name: &'a str,
    pub version_number: u32,
    pub source_hash: &'a str,
    pub source: &'a str,
    /// Only open comments are written, so the caller may pass them all.
    pub annotations: &'a [AnnotationView],
}

fn invalid(msg: impl Into<String>) -> CommandError {
    CommandError::new(ErrorKind::Invalid, msg)
}

fn label(n: usize) -> String {
    format!("DOC-{n:03}")
}

/// The prompt for `docs`, in the order given (D11). The `Export:` line is left out when `export_id` is None, which is
/// the text the id is derived from (D12).
pub fn build_export(project: &str, export_id: Option<&ExportId>, docs: &[Section]) -> String {
    let mut out = String::from("# Review Instructions\n\n");
    out.push_str(&format!("Project: {project}\n"));
    if let Some(id) = export_id {
        out.push_str(&format!("Export: {}\n", String::from(id.clone())));
    }
    out.push_str("Documents:\n");
    for (n, d) in docs.iter().enumerate() {
        out.push_str(&format!(
            "- {} · {} · version {}, sha256 {}\n",
            label(n + 1),
            d.name,
            d.version_number,
            d.source_hash
        ));
    }
    out.push_str("\n## Instructions\n\n");
    out.push_str("Apply only the requested revisions to the documents listed above.\n");
    out.push_str("Preserve every section and passage that is not mentioned.\n");
    out.push_str("If a target is ambiguous or the instructions conflict, report the problem instead of guessing.\n");
    out.push_str("If comments on different documents conflict, report the conflict instead of choosing one.\n");
    for (n, d) in docs.iter().enumerate() {
        out.push_str(&format!(
            "\n## {} · {} · version {}\n\n",
            label(n + 1),
            d.name,
            d.version_number
        ));
        let sections = comment_sections(d.source, d.annotations);
        if sections.is_empty() {
            out.push_str("There are no comments.\n");
        }
        out.push_str(&sections);
    }
    out
}

/// `exp_` and 12 hex digits of the sha256 of the prompt without its `Export:` line (D12).
pub fn export_id_of(project: &str, docs: &[Section]) -> Result<ExportId, CommandError> {
    let body = build_export(project, None, docs);
    ExportId::try_from(format!("exp_{}", &sha256_hex(body.as_bytes())[..12])).map_err(invalid)
}

/// The documents an export covers, in project order.
fn chosen<'a>(p: &'a ProjectRef, req: &Request) -> Result<Vec<&'a DocumentEntry>, CommandError> {
    let picked: Vec<&DocumentEntry> = match req.scope {
        ExportScope::Project => p.documents.iter().collect(),
        ExportScope::Document => {
            let Some(active) = req.active else {
                return Err(invalid("open a project document to export it"));
            };
            p.documents
                .iter()
                .filter(|d| d.relative_path == active)
                .collect()
        }
        ExportScope::Selected => {
            for id in req.document_ids {
                let known = p
                    .documents
                    .iter()
                    .any(|d| project_document_id(p.id, &d.relative_path).is_ok_and(|x| &x == id));
                if !known {
                    return Err(invalid(format!(
                        "{} is not a document of this project",
                        String::from(id.clone())
                    )));
                }
            }
            p.documents
                .iter()
                .filter(|d| {
                    project_document_id(p.id, &d.relative_path)
                        .is_ok_and(|x| req.document_ids.contains(&x))
                })
                .collect()
        }
    };
    if picked.is_empty() {
        return Err(invalid("choose at least one document to export"));
    }
    Ok(picked)
}

struct Gathered {
    id: DocumentId,
    name: String,
    relative_path: String,
    version: DocumentVersion,
    source_hash: String,
    source: String,
    /// The comments that are in this export.
    views: Vec<AnnotationView>,
    /// The open comments left out of it by the user.
    left_out: Vec<AnnotationView>,
}

/// Pins the file if it moved since the active snapshot (D10), then reads its open round's comments.
fn gather(
    p: &ProjectRef,
    store: &Store,
    entry: &DocumentEntry,
    excluded: &[Exclusion],
    now: &str,
) -> Result<Gathered, CommandError> {
    let rel = &entry.relative_path;
    let (file, version) = versions::pin_working(p.root, p.id, rel, now)?;
    let doc = open_in_project(p.root, p.id, rel)?;
    if doc.source_hash != version.content_hash {
        return Err(CommandError::io(format!(
            "\"{rel}\" changed while the export was being made. Try again."
        )));
    }
    let scope = Scope::Project {
        id: p.id.clone(),
        root: p.root.to_path_buf(),
        relative_path: rel.clone(),
    };
    let round = versions::open_round(&file)?.id.clone();
    let (left_out, views) = store
        .for_scope(&scope)
        .list_in(&doc, &round)?
        .into_iter()
        .partition(|v| {
            excluded
                .iter()
                .any(|x| x.document_id == doc.document_id && x.annotation_id == v.annotation.id)
        });
    Ok(Gathered {
        id: doc.document_id,
        name: entry.name.clone(),
        relative_path: rel.clone(),
        version,
        source_hash: doc.source_hash,
        source: doc.source,
        views,
        left_out,
    })
}

/// Every open comment of a document in prompt order, then the left-out ones, each marked.
fn candidates(included: &[AnnotationView], left_out: &[AnnotationView]) -> Vec<Candidate> {
    let one = |v: &AnnotationView, included| Candidate {
        annotation_id: v.annotation.id.clone(),
        quote: v.annotation.anchor.exact.clone(),
        text: v.annotation.text.clone(),
        included,
    };
    open_sorted(included)
        .into_iter()
        .map(|v| one(v, true))
        .chain(open_sorted(left_out).into_iter().map(|v| one(v, false)))
        .collect()
}

/// Builds the preview of `req`. Pins a document whose file differs from its active snapshot, and writes nothing else.
pub fn preview(
    p: &ProjectRef,
    store: &Store,
    req: &Request,
    now: &str,
) -> Result<Built, CommandError> {
    let gathered = chosen(p, req)?
        .into_iter()
        .map(|e| gather(p, store, e, req.excluded, now))
        .collect::<Result<Vec<_>, _>>()?;
    let sections: Vec<Section> = gathered
        .iter()
        .map(|g| Section {
            name: &g.name,
            version_number: g.version.version_number,
            source_hash: &g.source_hash,
            source: &g.source,
            annotations: &g.views,
        })
        .collect();
    let export_id = export_id_of(p.name, &sections)?;
    let prompt = build_export(p.name, Some(&export_id), &sections);

    let mut documents = vec![];
    let mut warnings = vec![];
    let mut annotation_ids = vec![];
    for g in &gathered {
        let open = open_sorted(&g.views);
        let mut own: Vec<String> = open
            .iter()
            .flat_map(|v| {
                let id = String::from(v.annotation.id.clone());
                warning_lines(v)
                    .into_iter()
                    .map(move |w| format!("{id}: {w}"))
            })
            .collect();
        if open.is_empty() {
            own.push("no comments to export".into());
        }
        warnings.extend(own.iter().map(|w| format!("{}: {w}", g.name)));
        annotation_ids.extend(open.iter().map(|v| v.annotation.id.clone()));
        documents.push(PreviewDocument {
            document_id: g.id.clone(),
            name: g.name.clone(),
            version_number: g.version.version_number,
            comments: open.len(),
            candidates: candidates(&g.views, &g.left_out),
            warnings: own,
        });
    }
    Ok(Built {
        preview: ExportPreview {
            export_id,
            action_count: annotation_ids.len(),
            documents,
            warnings,
            bytes: prompt.len(),
            token_estimate: prompt.chars().count().div_ceil(4),
            prompt,
        },
        version_refs: gathered.iter().map(|g| g.version.id.clone()).collect(),
        annotation_ids,
        scope: req.scope,
        whole_project: gathered.len() == p.documents.len(),
        documents: gathered
            .into_iter()
            .map(|g| BuiltDoc {
                relative_path: g.relative_path,
                version: g.version,
                source: g.source,
                views: open_sorted(&g.views).into_iter().cloned().collect(),
            })
            .collect(),
    })
}

/// When the export `id` was first recorded, if it was. A package uses it so saving the same export again gives the
/// same bytes (D16).
pub fn recorded_at(root: &Path, id: &ExportId) -> Result<Option<String>, CommandError> {
    let path = root
        .join(".review-workspace")
        .join("exports")
        .join(String::from(id.clone()))
        .join("export.json");
    Ok(read_versioned_json::<ExportSnapshot>(&path, "export record")?.map(|r| r.created_at))
}

/// Writes `<root>/.review-workspace/exports/<id>/export.json` for the export `expected` the user previewed (D14).
/// The state is built again, so a record can only describe what really exists. If it no longer gives `expected`,
/// nothing is written and the error is `conflict`. A record that exists is kept and returned: the same id is the
/// same content.
pub fn record(
    p: &ProjectRef,
    store: &Store,
    req: &Request,
    expected: &ExportId,
    format: ExportFormat,
    output: Option<String>,
    now: &str,
) -> Result<ExportSnapshot, CommandError> {
    let built = preview(p, store, req, now)?;
    if &built.preview.export_id != expected {
        return Err(CommandError::new(
            ErrorKind::Conflict,
            "the comments or versions changed since the preview. Preview again before copying.",
        ));
    }
    let record = ExportSnapshot {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        id: built.preview.export_id.clone(),
        created_at: now.to_string(),
        format,
        document_version_refs: built.version_refs,
        annotation_ids: built.annotation_ids,
        payload_hash: sha256_hex(built.preview.prompt.as_bytes()),
        relative_output_path: output,
    };
    let dir = p
        .root
        .join(".review-workspace")
        .join("exports")
        .join(String::from(record.id.clone()));
    let path = dir.join("export.json");
    let mut json = serde_json::to_string_pretty(&record).map_err(CommandError::io)?;
    json.push('\n');
    fs::create_dir_all(&dir).map_err(CommandError::io)?;
    match write_new(&path, json.as_bytes()) {
        Ok(()) => Ok(record),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            read_versioned_json::<ExportSnapshot>(&path, "export record")?
                .ok_or_else(|| CommandError::io("the export record disappeared"))
        }
        Err(e) => Err(CommandError::io(format!(
            "could not save the export record: {e}"
        ))),
    }
}
