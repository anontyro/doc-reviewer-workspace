//! The export service: scope, exclusions, pinning, the derived id and the record (F4 spec D10 to D14).
use llm_review_workspace_lib::document::{open_in_project, project_document_id, ErrorKind, Scope};
use llm_review_workspace_lib::domain::entities::{
    AnnotationId, DocumentId, ExportFormat, ProjectId, VersionOrigin,
};
use llm_review_workspace_lib::export::{self, Exclusion, ExportScope, ProjectRef, Request};
use llm_review_workspace_lib::project::{versions, DocumentEntry, Projects};
use llm_review_workspace_lib::store::Store;
use std::{fs, path::PathBuf};

mod common;
use common::Temp;

const T1: &str = "2026-12-03T10:00:00Z";
const T2: &str = "2026-12-03T11:00:00Z";
const T3: &str = "2026-12-03T12:00:00Z";

struct World {
    _t: Temp,
    root: PathBuf,
    project: ProjectId,
    store: Store,
    docs: Vec<DocumentEntry>,
}

/// A project named "Launch" with `a.md` and `b.md` added, the way the app does it.
fn world(tag: &str) -> World {
    let t = Temp::new(tag);
    let projects = Projects::new(t.0.join("appdata").join("library.json"));
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    let view = projects.create(&root, "Launch", T1).unwrap();
    for (name, text) in [
        ("a.md", "# A\n\nAlpha beta gamma.\n\nDelta epsilon.\n"),
        ("b.md", "# B\n\nOne two. One two.\n\nThree.\n"),
    ] {
        let f = t.file(name, text.as_bytes());
        projects.add_document(&root, &f, T1).unwrap();
    }
    let root = fs::canonicalize(&root).unwrap();
    let docs = projects.view_of(&root).unwrap().documents;
    World {
        store: Store::new(t.0.join("comments")),
        root,
        project: view.id,
        docs,
        _t: t,
    }
}

impl World {
    fn id(&self, rel: &str) -> DocumentId {
        project_document_id(&self.project, rel).unwrap()
    }
    fn scope(&self, rel: &str) -> Scope {
        Scope::Project {
            id: self.project.clone(),
            root: self.root.clone(),
            relative_path: rel.into(),
        }
    }
    /// Comments on the open round of `rel`, quoting `exact` (made against the file as it is now).
    fn comment(&self, rel: &str, exact: &str, text: &str) -> AnnotationId {
        let doc = open_in_project(&self.root, &self.project, rel).unwrap();
        let file = versions::ensure(&self.root, &self.project, rel, T1).unwrap();
        let round = versions::open_round(&file).unwrap().id.clone();
        self.store
            .for_scope(&self.scope(rel))
            .create_in(&doc, &round, exact, "", "", text, T1)
            .unwrap()
            .id
    }
    fn edit(&self, rel: &str, text: &str) {
        fs::write(self.root.join(rel), text).unwrap();
    }
    fn run<T>(
        &self,
        scope: ExportScope,
        ids: &[DocumentId],
        active: Option<&str>,
        excluded: &[Exclusion],
        f: impl FnOnce(&ProjectRef, &Request) -> T,
    ) -> T {
        f(
            &ProjectRef {
                root: &self.root,
                id: &self.project,
                name: "Launch",
                documents: &self.docs,
            },
            &Request {
                scope,
                document_ids: ids,
                active,
                excluded,
            },
        )
    }
    fn preview(
        &self,
        scope: ExportScope,
        ids: &[DocumentId],
        active: Option<&str>,
        excluded: &[Exclusion],
        now: &str,
    ) -> Result<export::Built, llm_review_workspace_lib::document::CommandError> {
        self.run(scope, ids, active, excluded, |p, r| {
            export::preview(p, &self.store, r, now)
        })
    }
    fn whole(&self) -> export::Built {
        self.preview(ExportScope::Project, &[], None, &[], T2)
            .unwrap()
    }
    fn exports_dir(&self) -> PathBuf {
        self.root.join(".review-workspace/exports")
    }
}

fn kind<T: std::fmt::Debug>(
    r: Result<T, llm_review_workspace_lib::document::CommandError>,
) -> ErrorKind {
    r.unwrap_err().kind
}

#[test]
fn each_scope_covers_the_documents_it_names_with_saved_comments_of_documents_that_are_not_open() {
    let w = world("exp-scope");
    w.comment("a.md", "Alpha beta gamma.", "fix alpha");
    w.comment("b.md", "Three.", "fix three");

    let one = w
        .preview(ExportScope::Document, &[], Some("b.md"), &[], T2)
        .unwrap();
    let names: Vec<_> = one
        .preview
        .documents
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["b.md"]);
    assert!(one.preview.prompt.contains("fix three") && !one.preview.prompt.contains("fix alpha"));

    // `a.md` is not open here, but its saved comment is still exported.
    let picked = w
        .preview(
            ExportScope::Selected,
            &[w.id("a.md")],
            Some("b.md"),
            &[],
            T2,
        )
        .unwrap();
    assert!(
        picked.preview.prompt.contains("fix alpha") && !picked.preview.prompt.contains("fix three")
    );

    let all = w.whole();
    let names: Vec<_> = all
        .preview
        .documents
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["a.md", "b.md"], "project order");
    assert_eq!(all.preview.action_count, 2);
    assert!(all.preview.prompt.contains("## DOC-001 · a.md · version 1"));
    assert!(all.preview.prompt.contains("## DOC-002 · b.md · version 1"));
}

#[test]
fn selected_documents_come_out_in_project_order_not_request_order() {
    let w = world("exp-order");
    let b_first = w
        .preview(
            ExportScope::Selected,
            &[w.id("b.md"), w.id("a.md"), w.id("b.md")],
            None,
            &[],
            T2,
        )
        .unwrap();
    let names: Vec<_> = b_first
        .preview
        .documents
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["a.md", "b.md"]);
}

#[test]
fn an_excluded_comment_is_not_exported_and_stays_saved() {
    let w = world("exp-exclude");
    let keep = w.comment("a.md", "Alpha beta gamma.", "keep me");
    let drop = w.comment("a.md", "Delta epsilon.", "drop me");
    let drop = Exclusion {
        document_id: w.id("a.md"),
        annotation_id: drop,
    };
    let built = w
        .preview(
            ExportScope::Project,
            &[],
            None,
            std::slice::from_ref(&drop),
            T2,
        )
        .unwrap();
    assert!(built.preview.prompt.contains("keep me") && !built.preview.prompt.contains("drop me"));
    assert_eq!(built.preview.action_count, 1);
    assert_eq!(built.annotation_ids, [keep]);
    // The left-out comment is still listed, marked out, so the user can put it back.
    let listed: Vec<_> = built.preview.documents[0]
        .candidates
        .iter()
        .map(|c| (c.text.as_str(), c.included))
        .collect();
    assert_eq!(listed, [("keep me", true), ("drop me", false)]);
    // Still there for the next export: nothing was stored on the comment.
    assert!(w.whole().preview.prompt.contains("drop me"));
}

#[test]
fn an_exclusion_names_its_document_because_comment_ids_repeat_between_documents() {
    let w = world("exp-excl-doc");
    w.comment("a.md", "Alpha beta gamma.", "alpha note");
    w.comment("b.md", "Three.", "three note");
    // Both comments are `rev_0001`. Excluding the one in a.md must not remove the one in b.md.
    let x = Exclusion {
        document_id: w.id("a.md"),
        annotation_id: AnnotationId::try_from("rev_0001".to_string()).unwrap(),
    };
    let built = w
        .preview(ExportScope::Project, &[], None, &[x], T2)
        .unwrap();
    assert!(!built.preview.prompt.contains("alpha note"));
    assert!(built.preview.prompt.contains("three note"));
}

#[test]
fn only_the_open_round_is_exported() {
    let w = world("exp-round");
    w.comment("a.md", "Alpha beta gamma.", "round one");
    let mut file = versions::ensure(&w.root, &w.project, "a.md", T1).unwrap();
    versions::start_round(&mut file, T2).unwrap();
    versions::save_index(&w.root, &file).unwrap();
    let built = w.whole();
    assert_eq!(built.preview.action_count, 0);
    assert!(!built.preview.prompt.contains("round one"));
}

#[test]
fn an_empty_selection_an_unknown_document_and_no_open_document_fail_invalid() {
    let w = world("exp-invalid");
    assert_eq!(
        kind(w.preview(ExportScope::Selected, &[], None, &[], T2)),
        ErrorKind::Invalid
    );
    let stranger = DocumentId::try_from("doc_0000000000000000".to_string()).unwrap();
    assert_eq!(
        kind(w.preview(ExportScope::Selected, &[stranger], None, &[], T2)),
        ErrorKind::Invalid
    );
    // A Quick Open file or no document gives `active: None`.
    assert_eq!(
        kind(w.preview(ExportScope::Document, &[], None, &[], T2)),
        ErrorKind::Invalid
    );
    assert_eq!(
        kind(w.preview(ExportScope::Document, &[], Some("nope.md"), &[], T2)),
        ErrorKind::Invalid
    );
    // Nothing was written by the failures.
    assert!(!w.exports_dir().exists());
}

#[test]
fn the_export_id_is_the_same_for_the_same_state_and_changes_with_any_input() {
    let w = world("exp-id");
    let c1 = w.comment("a.md", "Alpha beta gamma.", "one");
    w.comment("a.md", "Delta epsilon.", "two");
    let first = w.whole();
    assert_eq!(first.preview.export_id, w.whole().preview.export_id);
    assert!(first.preview.prompt.contains(&format!(
        "Export: {}\n",
        String::from(first.preview.export_id.clone())
    )));

    // An exclusion changes it.
    let x = Exclusion {
        document_id: w.id("a.md"),
        annotation_id: c1.clone(),
    };
    let excluded = w
        .preview(ExportScope::Project, &[], None, &[x], T2)
        .unwrap();
    assert_ne!(excluded.preview.export_id, first.preview.export_id);

    // Another scope changes it.
    let only_b = w
        .preview(ExportScope::Selected, &[w.id("b.md")], None, &[], T2)
        .unwrap();
    assert_ne!(only_b.preview.export_id, first.preview.export_id);

    // Edited comment text changes it.
    let doc = open_in_project(&w.root, &w.project, "a.md").unwrap();
    w.store
        .for_scope(&w.scope("a.md"))
        .update(&doc, &String::from(c1), "one, reworded", T3)
        .unwrap();
    let edited = w.whole();
    assert_ne!(edited.preview.export_id, first.preview.export_id);

    // A new version (the file moved on) changes it.
    w.edit("b.md", "# B\n\nOne two. One two.\n\nThree changed.\n");
    assert_ne!(w.whole().preview.export_id, edited.preview.export_id);
}

#[test]
fn a_file_that_moved_since_its_snapshot_is_pinned_and_the_export_names_that_version() {
    let w = world("exp-pin");
    w.comment("a.md", "Alpha beta gamma.", "on v1");
    w.edit(
        "a.md",
        "# A\n\nAlpha beta gamma, edited.\n\nDelta epsilon.\n",
    );
    let built = w
        .preview(ExportScope::Document, &[], Some("a.md"), &[], T2)
        .unwrap();
    assert_eq!(built.preview.documents[0].version_number, 2);
    assert!(built
        .preview
        .prompt
        .contains("## DOC-001 · a.md · version 2"));
    let index = versions::read(&w.root, &w.project, "a.md")
        .unwrap()
        .unwrap();
    assert_eq!(index.versions.len(), 2);
    assert_eq!(index.versions[1].origin, VersionOrigin::Pinned);
    assert_eq!(built.version_refs, [index.versions[1].id.clone()]);
    // The comment was made on version 1, so it says so rather than guessing.
    assert!(built
        .preview
        .warnings
        .iter()
        .any(|x| x.contains("earlier version")));

    // Asking again reuses the pinned version: no third one.
    w.preview(ExportScope::Document, &[], Some("a.md"), &[], T3)
        .unwrap();
    assert_eq!(
        versions::read(&w.root, &w.project, "a.md")
            .unwrap()
            .unwrap()
            .versions
            .len(),
        2
    );
}

#[test]
fn warnings_repeat_every_warning_of_the_prompt_and_name_documents_without_comments() {
    let w = world("exp-warn");
    w.comment("a.md", "Alpha beta gamma.", "will be ambiguous");
    w.comment("b.md", "Three.", "will be orphaned");
    // The quote now appears twice in a.md and nowhere in b.md. Both comments are also from an earlier version.
    w.edit("a.md", "# A\n\nAlpha beta gamma. Alpha beta gamma.\n");
    w.edit("b.md", "# B\n\nOne two.\n");
    let built = w.whole();
    let in_prompt: Vec<&str> = built
        .preview
        .prompt
        .lines()
        .filter_map(|l| l.strip_prefix("WARNING: "))
        .collect();
    assert_eq!(in_prompt.len(), 4, "{}", built.preview.prompt);
    for sentence in in_prompt {
        assert!(
            built.preview.warnings.iter().any(|x| x.ends_with(sentence)),
            "missing in the preview: {sentence}"
        );
    }
    assert_eq!(built.preview.warnings.len(), 4);
    assert!(built
        .preview
        .warnings
        .iter()
        .any(|x| x.contains("matches 2 places")));
    assert!(built
        .preview
        .warnings
        .iter()
        .any(|x| x.contains("not found")));

    let empty = w
        .preview(
            ExportScope::Selected,
            &[w.id("a.md")],
            None,
            &[x_all(&w)],
            T2,
        )
        .unwrap();
    assert_eq!(empty.preview.warnings, ["a.md: no comments to export"]);
    assert_eq!(
        empty.preview.documents[0].warnings,
        ["no comments to export"]
    );
}

/// Excludes a.md's only comment.
fn x_all(w: &World) -> Exclusion {
    Exclusion {
        document_id: w.id("a.md"),
        annotation_id: AnnotationId::try_from("rev_0001".to_string()).unwrap(),
    }
}

#[test]
fn size_and_token_estimate_count_the_prompt_the_user_will_copy() {
    let w = world("exp-size");
    w.comment("a.md", "Alpha beta gamma.", "é😀 text");
    let p = w.whole().preview;
    assert_eq!(p.bytes, p.prompt.len());
    assert_eq!(p.token_estimate, p.prompt.chars().count().div_ceil(4));
    assert!(
        p.bytes > p.prompt.chars().count(),
        "bytes are not characters"
    );
}

#[test]
fn recording_writes_the_record_once_and_a_second_copy_keeps_the_first() {
    let w = world("exp-record");
    let c = w.comment("a.md", "Alpha beta gamma.", "note");
    let built = w.whole();
    let id = built.preview.export_id.clone();
    let first = w
        .run(ExportScope::Project, &[], None, &[], |p, r| {
            export::record(p, &w.store, r, &id, ExportFormat::Prompt, None, T2)
        })
        .unwrap();
    assert_eq!(first.id, id);
    assert_eq!(first.format, ExportFormat::Prompt);
    assert_eq!(first.created_at, T2);
    assert_eq!(first.annotation_ids, [c]);
    assert_eq!(first.document_version_refs.len(), 2);
    assert_eq!(
        first.payload_hash,
        llm_review_workspace_lib::document::sha256_hex(built.preview.prompt.as_bytes())
    );
    let path = w
        .exports_dir()
        .join(String::from(id.clone()))
        .join("export.json");
    let on_disk = fs::read(&path).unwrap();

    // Copying the same state later keeps the record and its first `created_at`.
    let again = w
        .run(ExportScope::Project, &[], None, &[], |p, r| {
            export::record(p, &w.store, r, &id, ExportFormat::Prompt, None, T3)
        })
        .unwrap();
    assert_eq!(again.created_at, T2);
    assert_eq!(fs::read(&path).unwrap(), on_disk);
    assert_eq!(fs::read_dir(w.exports_dir()).unwrap().count(), 1);
}

#[test]
fn a_record_for_a_stale_preview_is_refused_and_writes_nothing() {
    let w = world("exp-stale");
    w.comment("a.md", "Alpha beta gamma.", "note");
    let id = w.whole().preview.export_id;
    w.comment("a.md", "Delta epsilon.", "added after the preview");
    let e = w
        .run(ExportScope::Project, &[], None, &[], |p, r| {
            export::record(p, &w.store, r, &id, ExportFormat::Prompt, None, T2)
        })
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert!(!w.exports_dir().exists());
}

#[test]
fn a_record_that_cannot_be_written_fails_io_and_leaves_no_partial_file() {
    let w = world("exp-io");
    let id = w.whole().preview.export_id;
    // `exports` is a file, so its folder cannot be made.
    fs::write(w.exports_dir(), b"in the way").unwrap();
    let e = w
        .run(ExportScope::Project, &[], None, &[], |p, r| {
            export::record(p, &w.store, r, &id, ExportFormat::Prompt, None, T2)
        })
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Io);
    assert_eq!(fs::read(w.exports_dir()).unwrap(), b"in the way");
}
