//! Version snapshots, rounds and the history view (F4 spec D1 to D8, R1).
use llm_review_workspace_lib::document::{
    document_from_bytes, open_in_project, project_document_id, ErrorKind, Scope,
};
use llm_review_workspace_lib::domain::entities::{ProjectId, RoundState, VersionId, VersionOrigin};
use llm_review_workspace_lib::domain::versions::VersionsFile;
use llm_review_workspace_lib::project::versions::{self, dir};
use llm_review_workspace_lib::project::Projects;
use llm_review_workspace_lib::store::Store;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

mod common;
use common::Temp;

const T1: &str = "2026-12-03T10:00:00Z";
const T2: &str = "2026-12-03T11:00:00Z";
const T3: &str = "2026-12-03T12:00:00Z";

struct World {
    t: Temp,
    root: PathBuf,
    project: ProjectId,
}

/// A project with `doc.md` added, the way the app does it.
fn world(tag: &str, doc: &[u8]) -> World {
    let t = Temp::new(tag);
    let projects = Projects::new(t.0.join("appdata").join("library.json"));
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    let view = projects.create(&root, "P", T1).unwrap();
    let source = t.file("doc.md", doc);
    projects.add_document(&root, &source, T1).unwrap();
    World {
        root: fs::canonicalize(&root).unwrap(),
        project: view.id,
        t,
    }
}

impl World {
    fn working(&self) -> PathBuf {
        self.root.join("doc.md")
    }
    fn index(&self) -> VersionsFile {
        versions::read(&self.root, &self.project, "doc.md")
            .unwrap()
            .expect("an index")
    }
    fn index_path(&self) -> PathBuf {
        let id = project_document_id(&self.project, "doc.md").unwrap();
        dir(&self.root, &id).join("index.json")
    }
    fn scope(&self) -> Scope {
        Scope::Project {
            id: self.project.clone(),
            root: self.root.clone(),
            relative_path: "doc.md".into(),
        }
    }
}

fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(
                    p.strip_prefix(base).unwrap().to_string_lossy().into_owned(),
                    fs::read(&p).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

#[test]
fn adding_a_document_makes_version_one_and_round_one() {
    let w = world("ver-add", b"# One\n");
    let f = w.index();
    assert_eq!(f.versions.len(), 1);
    let v = &f.versions[0];
    assert_eq!((v.version_number, v.origin), (1, VersionOrigin::Added));
    assert_eq!(f.active_version_id, v.id);
    assert_eq!(f.rounds.len(), 1);
    assert_eq!(f.rounds[0].state, RoundState::Open);
    assert_eq!(String::from(f.rounds[0].id.clone()), "rnd_0001");
    assert_eq!(f.rounds[0].document_version_id, v.id);
    // The snapshot sits beside the index under the documented name.
    let id = project_document_id(&w.project, "doc.md").unwrap();
    assert_eq!(
        v.snapshot_path,
        format!("v0001-{}.md", &v.content_hash[..8])
    );
    assert_eq!(
        fs::read(dir(&w.root, &id).join(&v.snapshot_path)).unwrap(),
        b"# One\n"
    );
}

#[test]
fn a_snapshot_is_the_exact_bytes_crlf_and_no_final_newline() {
    for (tag, bytes) in [
        ("crlf", b"# A\r\n\r\nline\r\n".as_slice()),
        ("nofinal", b"# A\n\nno newline".as_slice()),
        ("mixed", b"a\r\nb\nc\r\n".as_slice()),
    ] {
        let w = world(&format!("ver-bytes-{tag}"), bytes);
        let f = w.index();
        let id = project_document_id(&w.project, "doc.md").unwrap();
        assert_eq!(
            fs::read(dir(&w.root, &id).join(&f.versions[0].snapshot_path)).unwrap(),
            bytes,
            "{tag}"
        );
    }
}

#[test]
fn ensure_with_an_index_changes_nothing_even_if_the_file_changed() {
    let w = world("ver-ensure", b"# One\n");
    let before = tree(&w.root.join(".review-workspace/versions"));
    fs::write(w.working(), b"# Edited\n").unwrap();
    let f = versions::ensure(&w.root, &w.project, "doc.md", T2).unwrap();
    assert_eq!(f.versions.len(), 1, "an edit is not a version");
    assert_eq!(tree(&w.root.join(".review-workspace/versions")), before);
}

#[test]
fn a_project_from_f3_gets_version_one_that_its_comments_belong_to() {
    let w = world("ver-f3", b"# T\n\nAlpha beta gamma.\n");
    let store = Store::new(w.t.0.join("appdata/annotations"));
    let doc = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    // F3 comments were all made on rnd_0001, before any version existed.
    store
        .for_scope(&w.scope())
        .create(&doc, "beta", "Alpha ", " gamma.", "note", T1)
        .unwrap();
    fs::remove_dir_all(w.root.join(".review-workspace/versions")).unwrap();

    let f = versions::ensure(&w.root, &w.project, "doc.md", T2).unwrap();
    let round = versions::open_round(&f).unwrap().id.clone();
    assert_eq!(String::from(round.clone()), "rnd_0001");
    let listed = store.for_scope(&w.scope()).list_in(&doc, &round).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].stale);
}

#[test]
fn an_unreadable_newer_or_foreign_index_is_never_overwritten() {
    for (tag, content) in [
        ("garbage", b"not json".to_vec()),
        ("newer", {
            let w = world("ver-newer-src", b"# One\n");
            let mut v: serde_json::Value =
                serde_json::from_slice(&fs::read(w.index_path()).unwrap()).unwrap();
            v["schema_version"] = "2.0.0".into();
            serde_json::to_vec(&v).unwrap()
        }),
        ("foreign", {
            let w = world("ver-foreign-src", b"# One\n");
            let mut v: serde_json::Value =
                serde_json::from_slice(&fs::read(w.index_path()).unwrap()).unwrap();
            v["document_id"] = "doc_ffffffffffffffff".into();
            serde_json::to_vec(&v).unwrap()
        }),
    ] {
        let w = world(&format!("ver-bad-{tag}"), b"# One\n");
        fs::write(w.index_path(), &content).unwrap();
        for result in [
            versions::ensure(&w.root, &w.project, "doc.md", T2).map(|_| ()),
            versions::pin_working(&w.root, &w.project, "doc.md", T2).map(|_| ()),
            versions::read(&w.root, &w.project, "doc.md").map(|_| ()),
        ] {
            assert_eq!(result.unwrap_err().kind, ErrorKind::Io, "{tag}");
        }
        assert_eq!(fs::read(w.index_path()).unwrap(), content, "{tag}");
    }
}

#[test]
fn pinning_makes_a_version_only_when_the_file_differs_and_reuses_equal_bytes() {
    let w = world("ver-pin", b"# One\n");
    let v1 = w.index().versions[0].clone();

    let (f, same) = versions::pin_working(&w.root, &w.project, "doc.md", T2).unwrap();
    assert_eq!((f.versions.len(), same.id.clone()), (1, v1.id.clone()));

    fs::write(w.working(), b"# Two\n").unwrap();
    let (f, v2) = versions::pin_working(&w.root, &w.project, "doc.md", T2).unwrap();
    assert_eq!((v2.version_number, v2.origin), (2, VersionOrigin::Pinned));
    assert_eq!(f.active_version_id, v2.id);
    assert_eq!(f.rounds.len(), 1, "a pin does not start a round");
    assert_eq!(w.index().active_version_id, v2.id, "and it is saved");

    // Back to the first bytes: no third snapshot, version 1 is active again (D3).
    fs::write(w.working(), b"# One\n").unwrap();
    let (f, back) = versions::pin_working(&w.root, &w.project, "doc.md", T3).unwrap();
    assert_eq!(back.id, v1.id);
    assert_eq!((f.versions.len(), f.active_version_id), (2, v1.id));
    assert_eq!(w.index().active_version_id, back.id);
}

#[test]
fn history_lists_versions_with_rounds_and_says_when_the_working_text_differs() {
    let w = world("ver-view", b"# One\n");
    let store = Store::new(w.t.0.join("appdata/annotations"));
    let count = |round: &_| {
        let doc = open_in_project(&w.root, &w.project, "doc.md").unwrap();
        store.for_scope(&w.scope()).count_in(&doc, round)
    };
    let v = versions::view(&w.root, &w.project, "doc.md", T2, count).unwrap();
    assert_eq!(v.versions.len(), 1);
    assert!(!v.working_differs);

    fs::write(w.working(), b"# One edited\n").unwrap();
    let v = versions::view(&w.root, &w.project, "doc.md", T2, count).unwrap();
    assert!(v.working_differs, "an edit shows, and makes no version");
    assert_eq!(v.versions.len(), 1);
}

#[test]
fn a_stored_version_is_read_without_writing_anything_and_its_comments_resolve_against_it() {
    let w = world("ver-read", b"# T\n\nAlpha beta gamma.\n");
    let store = Store::new(w.t.0.join("appdata/annotations"));
    let live = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    let f = versions::ensure(&w.root, &w.project, "doc.md", T1).unwrap();
    let round = versions::open_round(&f).unwrap().id.clone();
    store
        .for_scope(&w.scope())
        .create_in(&live, &round, "beta", "Alpha ", " gamma.", "on v1", T1)
        .unwrap();
    let v1 = f.versions[0].id.clone();

    // The file moves on and a second version exists.
    fs::write(w.working(), b"# T\n\nAlpha delta gamma.\n").unwrap();
    versions::pin_working(&w.root, &w.project, "doc.md", T2).unwrap();

    let before = tree(&w.root);
    let (version, r, bytes) =
        versions::version_bytes(&w.root, &w.project, "doc.md", &v1, T3).unwrap();
    assert_eq!(bytes, b"# T\n\nAlpha beta gamma.\n");
    assert_eq!(r.id, round);
    let snap = document_from_bytes(
        "doc.md".into(),
        "snapshot".into(),
        live.document_id.clone(),
        bytes,
    )
    .unwrap();
    assert_eq!(snap.version_id, version.id);
    let comments = store.for_scope(&w.scope()).list_in(&snap, &r.id).unwrap();
    assert_eq!(comments.len(), 1);
    assert!(!comments[0].stale, "made on this text, so not stale");
    assert_eq!(
        comments[0].current.confidence,
        llm_review_workspace_lib::domain::anchor::AnchorConfidence::Resolved
    );
    assert_eq!(tree(&w.root), before, "reading a version writes nothing");

    let unknown = VersionId::try_from("ver_0000000000000000".to_string()).unwrap();
    assert_eq!(
        versions::version_bytes(&w.root, &w.project, "doc.md", &unknown, T3)
            .unwrap_err()
            .kind,
        ErrorKind::Invalid
    );
}

#[test]
fn a_damaged_snapshot_is_refused_not_shown() {
    let w = world("ver-damaged", b"# One\n");
    let f = w.index();
    let id = project_document_id(&w.project, "doc.md").unwrap();
    let snap = dir(&w.root, &id).join(&f.versions[0].snapshot_path);
    fs::write(&snap, b"# Tampered\n").unwrap();
    let err =
        versions::version_bytes(&w.root, &w.project, "doc.md", &f.versions[0].id, T2).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
}

#[test]
fn comments_attach_to_the_round_they_were_made_in() {
    let w = world("ver-rounds", b"# T\n\nAlpha beta gamma.\n");
    let store = Store::new(w.t.0.join("appdata/annotations")).for_scope(&w.scope());
    let doc = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    let mut f = w.index();
    let r1 = versions::open_round(&f).unwrap().id.clone();
    store
        .create_in(&doc, &r1, "Alpha", "", " beta", "round one", T1)
        .unwrap();

    // A new round (what an import does): the first stays readable, the new one is empty.
    let r2 = versions::start_round(&mut f, T2).unwrap();
    versions::save_index(&w.root, &f).unwrap();
    assert_eq!(String::from(r2.clone()), "rnd_0002");
    assert_eq!(f.rounds[0].state, RoundState::Completed);
    assert_eq!(f.rounds[0].completed_at.as_deref(), Some(T2));
    assert_eq!(versions::open_round(&f).unwrap().id, r2);
    assert!(store.list_in(&doc, &r2).unwrap().is_empty());
    store
        .create_in(&doc, &r2, "gamma", " beta ", ".", "round two", T2)
        .unwrap();
    assert_eq!(store.list_in(&doc, &r1).unwrap().len(), 1);
    assert_eq!(
        store.list_in(&doc, &r2).unwrap()[0].annotation.text,
        "round two"
    );
    // Sequence ids keep counting across rounds, so an id is never reused.
    let ids: Vec<_> = [&r1, &r2]
        .iter()
        .map(|r| String::from(store.list_in(&doc, r).unwrap()[0].annotation.id.clone()))
        .collect();
    assert_eq!(ids, ["rev_0001", "rev_0002"]);
}

#[test]
fn a_version_belongs_to_the_latest_round_that_started_at_or_before_it() {
    let w = world("ver-roundof", b"# One\n");
    let mut f = w.index();
    let r1 = f.rounds[0].id.clone();
    versions::add_version(&mut f, b"# Two pinned\n", VersionOrigin::Pinned, T2).unwrap();
    versions::add_version(&mut f, b"# Three imported\n", VersionOrigin::Imported, T3).unwrap();
    let r2 = versions::start_round(&mut f, T3).unwrap();
    let rounds: Vec<_> = f
        .versions
        .iter()
        .map(|v| versions::round_of(&f, v).unwrap().id.clone())
        .collect();
    assert_eq!(rounds, [r1.clone(), r1, r2.clone()]);
}

#[test]
fn a_failed_snapshot_write_leaves_no_index_and_a_failed_index_write_leaves_an_unused_snapshot() {
    // Snapshot cannot be written: a file sits where the versions folder must go.
    let t = Temp::new("ver-fail-snap");
    let root = t.0.join("proj");
    fs::create_dir_all(root.join(".review-workspace")).unwrap();
    fs::write(root.join(".review-workspace/versions"), b"in the way").unwrap();
    fs::write(root.join("doc.md"), b"# One\n").unwrap();
    let project = ProjectId::try_from("proj_0123456789abcdef".to_string()).unwrap();
    let err = versions::ensure(&root, &project, "doc.md", T1).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
    assert_eq!(
        fs::read(root.join(".review-workspace/versions")).unwrap(),
        b"in the way"
    );

    // Index cannot be written: a folder sits where its temp file goes. The snapshot is already there, unused.
    let t = Temp::new("ver-fail-index");
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("doc.md"), b"# One\n").unwrap();
    let id = project_document_id(&project, "doc.md").unwrap();
    let folder = dir(&root, &id);
    fs::create_dir_all(folder.join(format!(".index.json.tmp-{}", std::process::id()))).unwrap();
    let err = versions::ensure(&root, &project, "doc.md", T1).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
    assert!(!folder.join("index.json").exists());
    let snapshots: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("v0001-"))
        .collect();
    assert_eq!(snapshots.len(), 1, "the snapshot is written first");
    // With the blocker gone, the next call succeeds and reuses that snapshot.
    fs::remove_dir(folder.join(format!(".index.json.tmp-{}", std::process::id()))).unwrap();
    let f = versions::ensure(&root, &project, "doc.md", T2).unwrap();
    assert_eq!(f.versions.len(), 1);
}

#[test]
fn a_quick_open_scope_has_no_versions() {
    let err = versions::project_scope(&Scope::QuickOpen).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Invalid);
    let w = world("ver-scope", b"# One\n");
    let scope = w.scope();
    let (id, root, rel) = versions::project_scope(&scope).unwrap();
    assert_eq!((id, root, rel), (&w.project, w.root.as_path(), "doc.md"));
}

#[test]
fn an_oversize_or_missing_working_file_fails_cleanly_and_writes_no_index() {
    let t = Temp::new("ver-oversize");
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    let project = ProjectId::try_from("proj_0123456789abcdef".to_string()).unwrap();
    assert!(versions::ensure(&root, &project, "gone.md", T1).is_err());
    fs::write(
        root.join("big.md"),
        vec![b'a'; llm_review_workspace_lib::document::MAX_BYTES as usize + 1],
    )
    .unwrap();
    assert_eq!(
        versions::ensure(&root, &project, "big.md", T1)
            .unwrap_err()
            .kind,
        ErrorKind::TooLarge
    );
    assert!(!root.join(".review-workspace").exists());
}

#[test]
fn an_index_whose_snapshot_name_is_a_path_is_refused_and_left_alone() {
    let w = world("ver-hostile", b"# One\n");
    let good = fs::read_to_string(w.index_path()).unwrap();
    let name = w.index().versions[0].snapshot_path.clone();
    for bad in ["../../x.md", "a/b.md", "..", ".hidden.md", "", "a\\b.md"] {
        let hostile = good.replace(&format!("\"{name}\""), &format!("{bad:?}"));
        assert_ne!(hostile, good);
        fs::write(w.index_path(), &hostile).unwrap();
        let e = versions::read(&w.root, &w.project, "doc.md").unwrap_err();
        assert!(
            e.message.contains("is not a snapshot name"),
            "{bad}: {}",
            e.message
        );
        assert_eq!(
            fs::read_to_string(w.index_path()).unwrap(),
            hostile,
            "{bad}"
        );
    }
}
