//! The review package: a deterministic zip of the previewed prompt, the exact source versions and the comments
//! (F4 spec D15 to D17). It is verified after it is built, before a file is written.
use crate::document::{sha256_hex, CommandError, ErrorKind, MAX_BYTES};
use crate::domain::anchor::AnchorConfidence;
use crate::domain::entities::{Annotation, DocumentId, ProjectId};
use crate::domain::entities::{ExportFormat, ExportId, ExportSnapshot};
use crate::domain::export::{
    ExportManifest, ManifestAnnotation, ManifestDocument, ManifestScope, ManifestTarget, TargetKind,
};
use crate::domain::schema_version::CURRENT_SCHEMA_VERSION;
use crate::export::{self, Built, ExportScope, ProjectRef, Request};
use crate::feedback::line_range;
use crate::project::{paths::validate_relative, versions};
use crate::store::atomic::write_atomic;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipArchive, ZipWriter};

/// The largest package, compressed or not (F4 spec D16).
pub const MAX_PACKAGE_BYTES: u64 = 100 * 1024 * 1024;

const MANIFEST: &str = "manifest.json";
const INSTRUCTIONS: &str = "instructions.md";
const METADATA: &str = "metadata/annotations.json";

/// The comments of a package as they are stored, per document.
#[derive(Debug, Serialize, Deserialize)]
struct Metadata {
    schema_version: String,
    documents: Vec<MetadataDocument>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MetadataDocument {
    document_id: DocumentId,
    relative_path: String,
    annotations: Vec<Annotation>,
}

fn io(msg: impl std::fmt::Display) -> CommandError {
    CommandError::io(msg)
}

fn too_large(msg: impl Into<String>) -> CommandError {
    CommandError::new(ErrorKind::TooLarge, msg)
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, CommandError> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn manifest_of(project: &ProjectId, created_at: &str, built: &Built) -> ExportManifest {
    ExportManifest {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        export_id: built.preview.export_id.clone(),
        project_id: project.clone(),
        created_at: created_at.to_string(),
        scope: match built.scope {
            ExportScope::Document => ManifestScope::Document,
            ExportScope::Selected => ManifestScope::Selected,
            ExportScope::Project => ManifestScope::Project,
        },
        partial: !built.whole_project,
        documents: built
            .documents
            .iter()
            .map(|d| ManifestDocument {
                document_id: d.version.document_id.clone(),
                version_id: d.version.id.clone(),
                relative_path: d.relative_path.clone(),
                sha256: sha256_hex(d.source.as_bytes()),
                annotations: d
                    .views
                    .iter()
                    .map(|v| {
                        let a = &v.annotation;
                        // Lines only for a quote that has one place now. Never a guess (PRD §6.3).
                        let lines = match (v.current.confidence, v.current.source_range) {
                            (AnchorConfidence::Resolved, Some(r)) => {
                                Some(line_range(&d.source, r.start, r.end))
                            }
                            _ => None,
                        };
                        ManifestAnnotation {
                            id: a.id.clone(),
                            action: a.action_type,
                            status: a.status,
                            user_instruction: a.text.clone(),
                            target: ManifestTarget {
                                kind: TargetKind::TextQuote,
                                exact: a.anchor.exact.clone(),
                                prefix: a.anchor.prefix.clone(),
                                suffix: a.anchor.suffix.clone(),
                                heading_path: a.anchor.heading_path.clone(),
                                source_line_start: lines.map(|l| l.0 as u32),
                                source_line_end: lines.map(|l| l.1 as u32),
                                confidence: v.current.confidence,
                            },
                        }
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Every file of the package, by path. Sorted by the map, so the zip order never depends on the input order.
fn entries(
    project: &ProjectId,
    created_at: &str,
    built: &Built,
) -> Result<BTreeMap<String, Vec<u8>>, CommandError> {
    let mut files = BTreeMap::new();
    let mut total = 0u64;
    for d in &built.documents {
        // The name comes from the project, but a forged one must never reach an entry name (D16).
        validate_relative(&d.relative_path)?;
        if d.source.len() as u64 > MAX_BYTES {
            return Err(too_large(format!(
                "\"{}\" is larger than 10 MiB",
                d.relative_path
            )));
        }
        total += d.source.len() as u64;
        files.insert(
            format!("sources/{}", d.relative_path),
            d.source.clone().into_bytes(),
        );
    }
    if total > MAX_PACKAGE_BYTES {
        return Err(too_large("the sources are larger than 100 MiB"));
    }
    let metadata = Metadata {
        schema_version: CURRENT_SCHEMA_VERSION.to_string(),
        documents: built
            .documents
            .iter()
            .map(|d| MetadataDocument {
                document_id: d.version.document_id.clone(),
                relative_path: d.relative_path.clone(),
                annotations: d.views.iter().map(|v| v.annotation.clone()).collect(),
            })
            .collect(),
    };
    files.insert(
        MANIFEST.into(),
        json(&manifest_of(project, created_at, built))?,
    );
    files.insert(METADATA.into(), json(&metadata)?);
    files.insert(
        INSTRUCTIONS.into(),
        built.preview.prompt.clone().into_bytes(),
    );
    Ok(files)
}

fn zip_of(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, CommandError> {
    // A fixed time and mode, and sorted names, so the same export is the same bytes.
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(name.as_str(), options).map_err(io)?;
        zip.write_all(bytes).map_err(io)?;
    }
    Ok(zip.finish().map_err(io)?.into_inner())
}

/// Opens the zip as the reader of a package would and checks it says what the export says (D17).
fn verify(
    zip: &[u8],
    root: &Path,
    project: &ProjectId,
    created_at: &str,
    built: &Built,
) -> Result<(), CommandError> {
    let bad = |what: &str| io(format!("the package failed its check: {what}"));
    let mut archive = ZipArchive::new(Cursor::new(zip)).map_err(io)?;
    let mut found: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(io)?;
        let name = f.name().to_string();
        if name.starts_with('/') || name.split('/').any(|p| p.is_empty() || p == "..") {
            return Err(bad(&format!("unsafe entry name {name}")));
        }
        let mut bytes = vec![];
        f.read_to_end(&mut bytes).map_err(io)?;
        found.insert(name, bytes);
    }
    let manifest: ExportManifest =
        serde_json::from_slice(found.get(MANIFEST).ok_or_else(|| bad("no manifest.json"))?)
            .map_err(|e| bad(&format!("the manifest does not parse: {e}")))?;
    if manifest != manifest_of(project, created_at, built) {
        return Err(bad("the manifest differs from the export"));
    }
    if found.get(INSTRUCTIONS).map(Vec::as_slice) != Some(built.preview.prompt.as_bytes()) {
        return Err(bad("instructions.md differs from the preview"));
    }
    let expected_names = built.documents.len() + 3;
    if found.len() != expected_names {
        return Err(bad("the package holds files it should not"));
    }
    for (m, d) in manifest.documents.iter().zip(&built.documents) {
        let in_zip = found
            .get(&format!("sources/{}", m.relative_path))
            .ok_or_else(|| bad(&format!("no source for {}", m.relative_path)))?;
        let on_disk = versions::read_snapshot(root, &m.document_id, &d.version)?;
        if sha256_hex(in_zip) != m.sha256 || *in_zip != on_disk {
            return Err(bad(&format!(
                "{} is not the stored snapshot",
                m.relative_path
            )));
        }
    }
    Ok(())
}

/// Builds the package of `built` and checks it. Writes nothing.
pub fn build_package(
    root: &Path,
    project: &ProjectId,
    created_at: &str,
    built: &Built,
) -> Result<Vec<u8>, CommandError> {
    let zip = zip_of(&entries(project, created_at, built)?)?;
    if zip.len() as u64 > MAX_PACKAGE_BYTES {
        return Err(too_large("the package is larger than 100 MiB"));
    }
    verify(&zip, root, project, created_at, built)?;
    Ok(zip)
}

/// Builds, checks and then writes the package to `dest` atomically. A failure leaves nothing behind.
pub fn write_package(
    dest: &Path,
    root: &Path,
    project: &ProjectId,
    created_at: &str,
    built: &Built,
) -> Result<(), CommandError> {
    let zip = build_package(root, project, created_at, built)?;
    write_atomic(dest, &zip).map_err(|e| io(format!("could not save the package: {e}")))
}

/// Saves the previewed export as a package at `dest`, then records it. The id is checked first, so a package of
/// something other than what the user previewed is never written (D14, D18).
pub fn save(
    dest: &Path,
    p: &ProjectRef,
    store: &Store,
    req: &Request,
    export_id: &ExportId,
    now: &str,
) -> Result<ExportSnapshot, CommandError> {
    let built = export::preview(p, store, req, now)?;
    if &built.preview.export_id != export_id {
        return Err(CommandError::new(
            ErrorKind::Conflict,
            "the comments or versions changed since the preview. Preview again before saving.",
        ));
    }
    let created_at = export::recorded_at(p.root, export_id)?.unwrap_or_else(|| now.to_string());
    write_package(dest, p.root, p.id, &created_at, &built)?;
    let output = std::fs::canonicalize(dest).ok().and_then(|d| {
        d.strip_prefix(p.root)
            .ok()
            .map(|r| r.to_string_lossy().into_owned())
    });
    export::record(p, store, req, export_id, ExportFormat::Package, output, now)
}
