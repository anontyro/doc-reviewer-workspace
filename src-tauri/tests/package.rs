//! The review package: layout, determinism, verification and path safety (F4 spec D15 to D17, AT-08).
use llm_review_workspace_lib::document::{open_in_project, ErrorKind, Scope};
use llm_review_workspace_lib::domain::entities::ExportFormat;
use llm_review_workspace_lib::domain::entities::{DocumentId, ProjectId};
use llm_review_workspace_lib::domain::export::{ExportManifest, ManifestScope};
use llm_review_workspace_lib::export::{self, Built, ExportScope, ProjectRef, Request};
use llm_review_workspace_lib::package::{self, build_package, write_package};
use llm_review_workspace_lib::project::{versions, DocumentEntry, Projects};
use llm_review_workspace_lib::store::Store;
use std::{collections::BTreeMap, fs, io::Read, path::PathBuf};

mod common;
use common::Temp;

const T1: &str = "2026-12-03T10:00:00Z";
const A: &str = "# A\n\nAlpha beta gamma.\n\nDelta epsilon.\n";
const B: &str = "# B\r\n\r\nOne two. One two.\r\n\r\nThree.\r\n"; // CRLF, with a repeated phrase

struct World {
    t: Temp,
    root: PathBuf,
    project: ProjectId,
    store: Store,
    docs: Vec<DocumentEntry>,
}

fn world(tag: &str) -> World {
    let t = Temp::new(tag);
    let projects = Projects::new(t.0.join("appdata").join("library.json"));
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    let view = projects.create(&root, "Launch", T1).unwrap();
    for (name, text) in [("a.md", A), ("b.md", B)] {
        let f = t.file(name, text.as_bytes());
        projects.add_document(&root, &f, T1).unwrap();
    }
    let root = fs::canonicalize(&root).unwrap();
    let docs = projects.view_of(&root).unwrap().documents;
    let w = World {
        store: Store::new(t.0.join("comments")),
        root,
        project: view.id,
        docs,
        t,
    };
    w.comment("a.md", "Alpha beta gamma.", "fix `alpha` 🙂");
    w.comment("a.md", "Delta epsilon.", "second");
    w.comment("b.md", "Three.", "fix three");
    w
}

impl World {
    fn comment(&self, rel: &str, exact: &str, text: &str) {
        let doc = open_in_project(&self.root, &self.project, rel).unwrap();
        let file = versions::ensure(&self.root, &self.project, rel, T1).unwrap();
        let round = versions::open_round(&file).unwrap().id.clone();
        let scope = Scope::Project {
            id: self.project.clone(),
            root: self.root.clone(),
            relative_path: rel.into(),
        };
        self.store
            .for_scope(&scope)
            .create_in(&doc, &round, exact, "", "", text, T1)
            .unwrap();
    }
    fn built(&self, scope: ExportScope, ids: &[DocumentId]) -> Built {
        export::preview(
            &ProjectRef {
                root: &self.root,
                id: &self.project,
                name: "Launch",
                documents: &self.docs,
            },
            &self.store,
            &Request {
                scope,
                document_ids: ids,
                active: Some("a.md"),
                excluded: &[],
            },
            T1,
        )
        .unwrap()
    }
    fn dest(&self, name: &str) -> PathBuf {
        self.t.0.join(name)
    }
}

fn unpack(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            (f.name().to_string(), b)
        })
        .collect()
}

fn sha(b: &[u8]) -> String {
    llm_review_workspace_lib::document::sha256_hex(b)
}

#[test]
fn a_two_document_package_unpacks_to_the_sources_the_comments_and_the_previewed_prompt() {
    let w = world("pkg-two");
    let built = w.built(ExportScope::Project, &[]);
    let dest = w.dest("out.zip");
    write_package(&dest, &w.root, &w.project, T1, &built).unwrap();
    let files = unpack(&fs::read(&dest).unwrap());

    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "instructions.md",
            "manifest.json",
            "metadata/annotations.json",
            "sources/a.md",
            "sources/b.md"
        ]
    );
    // The exact bytes of each source, CRLF included, and the prompt the user previewed.
    assert_eq!(files["sources/a.md"], A.as_bytes());
    assert_eq!(files["sources/b.md"], B.as_bytes());
    assert_eq!(files["instructions.md"], built.preview.prompt.as_bytes());

    let manifest: ExportManifest = serde_json::from_slice(&files["manifest.json"]).unwrap();
    assert_eq!(manifest.export_id, built.preview.export_id);
    assert_eq!(manifest.project_id, w.project);
    assert_eq!(
        (manifest.scope, manifest.partial),
        (ManifestScope::Project, false)
    );
    assert_eq!(manifest.documents.len(), 2);
    for (m, rel) in manifest.documents.iter().zip(["a.md", "b.md"]) {
        assert_eq!(m.relative_path, rel);
        assert_eq!(m.sha256, sha(&files[&format!("sources/{rel}")]));
    }
    let a = &manifest.documents[0];
    assert_eq!(a.annotations.len(), 2);
    assert_eq!(a.annotations[0].user_instruction, "fix `alpha` 🙂");
    assert_eq!(a.annotations[0].target.exact, "Alpha beta gamma.");
    assert_eq!(a.annotations[0].target.source_line_start, Some(3));

    // The comments file holds them as stored.
    let meta: serde_json::Value =
        serde_json::from_slice(&files["metadata/annotations.json"]).unwrap();
    assert_eq!(meta["schema_version"], "1.0.0");
    assert_eq!(meta["documents"][0]["annotations"][1]["text"], "second");
    assert_eq!(meta["documents"][1]["annotations"][0]["text"], "fix three");
}

#[test]
fn a_partial_package_holds_only_the_chosen_documents_sources_and_comments() {
    let w = world("pkg-partial");
    let only_b = DocumentId::try_from(
        llm_review_workspace_lib::document::project_document_id(&w.project, "b.md")
            .map(String::from)
            .unwrap(),
    )
    .unwrap();
    let built = w.built(ExportScope::Selected, &[only_b]);
    let zip = build_package(&w.root, &w.project, T1, &built).unwrap();
    let files = unpack(&zip);
    assert!(files.contains_key("sources/b.md") && !files.contains_key("sources/a.md"));
    let manifest: ExportManifest = serde_json::from_slice(&files["manifest.json"]).unwrap();
    assert_eq!(
        (manifest.scope, manifest.partial),
        (ManifestScope::Selected, true)
    );
    let meta = String::from_utf8(files["metadata/annotations.json"].clone()).unwrap();
    assert!(meta.contains("fix three") && !meta.contains("second"));
}

#[test]
fn the_same_export_gives_the_same_bytes_whatever_the_request_order() {
    let w = world("pkg-det");
    let id = |rel: &str| {
        llm_review_workspace_lib::document::project_document_id(&w.project, rel).unwrap()
    };
    let one = build_package(
        &w.root,
        &w.project,
        T1,
        &w.built(ExportScope::Selected, &[id("a.md"), id("b.md")]),
    )
    .unwrap();
    let two = build_package(
        &w.root,
        &w.project,
        T1,
        &w.built(ExportScope::Selected, &[id("b.md"), id("a.md")]),
    )
    .unwrap();
    let three =
        build_package(&w.root, &w.project, T1, &w.built(ExportScope::Project, &[])).unwrap();
    assert_eq!(one, two);
    // Scope is in the manifest, so `selected` and `project` differ in that one field only.
    assert_ne!(one, three);
    // Written twice to two files: identical.
    let built = w.built(ExportScope::Project, &[]);
    write_package(&w.dest("1.zip"), &w.root, &w.project, T1, &built).unwrap();
    write_package(&w.dest("2.zip"), &w.root, &w.project, T1, &built).unwrap();
    assert_eq!(
        fs::read(w.dest("1.zip")).unwrap(),
        fs::read(w.dest("2.zip")).unwrap()
    );
}

#[test]
fn a_forged_relative_path_is_refused_before_anything_is_written() {
    for bad in [
        "../x.md",
        "/abs.md",
        "nested/a.md",
        "",
        ".hidden.md",
        "a\\b.md",
    ] {
        let w = world("pkg-forged");
        let mut built = w.built(ExportScope::Project, &[]);
        built.documents[0].relative_path = bad.into();
        let dest = w.dest("out.zip");
        let e = write_package(&dest, &w.root, &w.project, T1, &built).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Invalid, "{bad:?}");
        assert!(!dest.exists(), "{bad:?}");
    }
}

#[test]
fn a_source_over_10_mib_or_a_package_over_100_mib_fails_too_large() {
    let w = world("pkg-big");
    let mut built = w.built(ExportScope::Project, &[]);
    built.documents[0].source = "x".repeat(10 * 1024 * 1024 + 1);
    let dest = w.dest("out.zip");
    let e = write_package(&dest, &w.root, &w.project, T1, &built).unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooLarge);
    assert!(!dest.exists());

    // Eleven documents of 10 MiB each are 110 MiB together.
    let mut built = w.built(ExportScope::Project, &[]);
    let template = built.documents.remove(0);
    for i in 0..11 {
        let mut d = clone_doc(&template);
        d.relative_path = format!("d{i}.md");
        d.source = "y".repeat(10 * 1024 * 1024);
        built.documents.push(d);
    }
    let e = write_package(&dest, &w.root, &w.project, T1, &built).unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooLarge);
    assert!(!dest.exists());
}

fn clone_doc(d: &export::BuiltDoc) -> export::BuiltDoc {
    export::BuiltDoc {
        relative_path: d.relative_path.clone(),
        version: d.version.clone(),
        source: d.source.clone(),
        views: d.views.clone(),
    }
}

#[test]
fn a_package_that_does_not_match_the_stored_snapshot_is_not_written() {
    let w = world("pkg-tamper");
    let built = w.built(ExportScope::Project, &[]);
    // The snapshot on disk no longer matches what the export says it holds.
    let id = &built.documents[0].version.document_id;
    let snap = versions::dir(&w.root, id).join(&built.documents[0].version.snapshot_path);
    fs::write(&snap, b"tampered").unwrap();
    let dest = w.dest("out.zip");
    let e = write_package(&dest, &w.root, &w.project, T1, &built).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Io);
    assert!(!dest.exists());

    // The source in the export differs from the snapshot: caught by the check, not trusted.
    let w = world("pkg-tamper2");
    let mut built = w.built(ExportScope::Project, &[]);
    built.documents[0].source.push_str("extra");
    let e = write_package(&w.dest("o.zip"), &w.root, &w.project, T1, &built).unwrap_err();
    assert!(
        e.message.contains("not the stored snapshot"),
        "{}",
        e.message
    );
    assert!(!w.dest("o.zip").exists());
}

#[test]
fn a_failed_write_leaves_no_temp_file_and_no_export_record() {
    let w = world("pkg-fail");
    let built = w.built(ExportScope::Project, &[]);
    let dest = w.t.0.join("no-such-folder").join("out.zip");
    let e = write_package(&dest, &w.root, &w.project, T1, &built).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Io);
    assert!(!w.t.0.join("no-such-folder").exists());
    assert!(!w.root.join(".review-workspace/exports").exists());
    let leftovers: Vec<_> = fs::read_dir(&w.t.0)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn every_entry_has_a_fixed_time_and_mode_so_bytes_do_not_depend_on_when_it_was_saved() {
    let w = world("pkg-time");
    let zip = build_package(&w.root, &w.project, T1, &w.built(ExportScope::Project, &[])).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    for i in 0..archive.len() {
        let f = archive.by_index(i).unwrap();
        let t = f.last_modified().unwrap();
        assert_eq!(
            (
                t.year(),
                t.month(),
                t.day(),
                t.hour(),
                t.minute(),
                t.second()
            ),
            (1980, 1, 1, 0, 0, 0),
            "{}",
            f.name()
        );
        assert_eq!(f.unix_mode().unwrap() & 0o777, 0o644, "{}", f.name());
    }
}

fn project_ref(w: &World) -> ProjectRef<'_> {
    ProjectRef {
        root: &w.root,
        id: &w.project,
        name: "Launch",
        documents: &w.docs,
    }
}

const WHOLE: Request<'static> = Request {
    scope: ExportScope::Project,
    document_ids: &[],
    active: Some("a.md"),
    excluded: &[],
};

#[test]
fn saving_a_package_checks_the_preview_id_first_and_records_the_file_it_wrote() {
    let w = world("pkg-save");
    let id = w.built(ExportScope::Project, &[]).preview.export_id;

    // An id that is not the preview's writes nothing and records nothing.
    let stale = serde_json::from_str("\"exp_000000000000\"").unwrap();
    let dest = w.root.join("out.zip");
    let e = package::save(&dest, &project_ref(&w), &w.store, &WHOLE, &stale, T1).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert!(!dest.exists());
    assert!(!w.root.join(".review-workspace/exports").exists());

    // The right id writes the package and records it as a package, naming the file inside the project.
    let record = package::save(&dest, &project_ref(&w), &w.store, &WHOLE, &id, T1).unwrap();
    assert_eq!(record.format, ExportFormat::Package);
    assert_eq!(record.relative_output_path.as_deref(), Some("out.zip"));
    assert_eq!(
        unpack(&fs::read(&dest).unwrap())["instructions.md"],
        w.built(ExportScope::Project, &[]).preview.prompt.as_bytes()
    );
    assert!(w
        .root
        .join(format!(
            ".review-workspace/exports/{}/export.json",
            String::from(id)
        ))
        .is_file());
}
