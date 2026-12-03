//! Import as a new version: the order of its steps, what it keeps and what it refuses (F4 spec D19, D20, AT-05).
use llm_review_workspace_lib::document::{
    open_in_project, project_document_id, sha256_hex, AppState, ErrorKind, Scope,
};
use llm_review_workspace_lib::domain::entities::{ProjectId, RoundState, VersionOrigin};
use llm_review_workspace_lib::import::{self, Pending};
use llm_review_workspace_lib::project::backup::Backups;
use llm_review_workspace_lib::project::{versions, Projects};
use llm_review_workspace_lib::store::Store;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

mod common;
use common::Temp;

const T1: &str = "2026-12-03T10:00:00Z";
const T2: &str = "2026-12-03T11:00:00Z";
const V1: &str = "# T\n\nAlpha beta gamma.\n";
const V2: &str = "# T\n\nAlpha delta gamma.\n";

struct World {
    t: Temp,
    root: PathBuf,
    project: ProjectId,
    state: AppState,
    backups: Backups,
    store: Store,
}

fn world(tag: &str) -> World {
    let t = Temp::new(tag);
    let projects = Projects::new(t.0.join("appdata").join("library.json"));
    let root = t.0.join("proj");
    fs::create_dir_all(&root).unwrap();
    let view = projects.create(&root, "P", T1).unwrap();
    projects
        .add_document(&root, &t.file("doc.md", V1.as_bytes()), T1)
        .unwrap();
    let root = fs::canonicalize(&root).unwrap();
    let w = World {
        backups: Backups::new(t.0.join("appdata").join("backups")),
        store: Store::new(t.0.join("comments")),
        state: AppState::default(),
        project: view.id,
        root,
        t,
    };
    w.open();
    w
}

impl World {
    fn scope(&self) -> Scope {
        Scope::Project {
            id: self.project.clone(),
            root: self.root.clone(),
            relative_path: "doc.md".into(),
        }
    }
    /// Reads the file fresh and makes it the active document, as `open_project_document` does.
    fn open(&self) -> String {
        let doc = open_in_project(&self.root, &self.project, "doc.md").unwrap();
        let hash = doc.source_hash.clone();
        self.state.set_in(doc, self.scope()).unwrap();
        hash
    }
    fn working(&self) -> PathBuf {
        self.root.join("doc.md")
    }
    fn index(&self) -> llm_review_workspace_lib::domain::versions::VersionsFile {
        versions::read(&self.root, &self.project, "doc.md")
            .unwrap()
            .unwrap()
    }
    fn vdir(&self) -> PathBuf {
        let id = project_document_id(&self.project, "doc.md").unwrap();
        versions::dir(&self.root, &id)
    }
    fn import(
        &self,
        bytes: &[u8],
        expected: &str,
    ) -> Result<String, llm_review_workspace_lib::document::CommandError> {
        self.state
            .import_active("doc.md", bytes, expected, &self.backups, T2)
            .map(|d| d.source)
    }
    fn comment(&self, exact: &str, text: &str) {
        let doc = open_in_project(&self.root, &self.project, "doc.md").unwrap();
        let round = versions::open_round(&self.index()).unwrap().id.clone();
        self.store
            .for_scope(&self.scope())
            .create_in(&doc, &round, exact, "", "", text, T1)
            .unwrap();
    }
}

fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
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
fn an_import_makes_a_new_active_version_completes_the_round_and_keeps_old_comments_byte_for_byte() {
    let w = world("imp-at05");
    w.comment("beta", "make it delta");
    let comments_path = w.root.join(".review-workspace/annotations");
    let comments_before = tree(&comments_path);
    let v1 = w.index().versions[0].clone();

    let shown = w.open();
    let text = w.import(V2.as_bytes(), &shown).unwrap();
    assert_eq!(text, V2);
    assert_eq!(fs::read(w.working()).unwrap(), V2.as_bytes());

    let f = w.index();
    assert_eq!(f.versions.len(), 2);
    assert_eq!(f.versions[0], v1, "version 1 is unchanged");
    assert_eq!(
        fs::read(w.vdir().join(&v1.snapshot_path)).unwrap(),
        V1.as_bytes()
    );
    let v2 = &f.versions[1];
    assert_eq!((v2.version_number, v2.origin), (2, VersionOrigin::Imported));
    assert_eq!(v2.content_hash, sha256_hex(V2.as_bytes()));
    assert_eq!(f.active_version_id, v2.id);
    assert_eq!(f.rounds.len(), 2);
    assert_eq!(f.rounds[0].state, RoundState::Completed);
    assert_eq!(f.rounds[0].completed_at.as_deref(), Some(T2));
    assert_eq!(f.rounds[1].state, RoundState::Open);
    assert_eq!(f.rounds[1].document_version_id, v2.id);

    // The comments file was not touched: the old comment is still in round one, and round two is empty.
    assert_eq!(tree(&comments_path), comments_before);
    let doc = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    let store = w.store.for_scope(&w.scope());
    assert_eq!(store.list_in(&doc, &f.rounds[0].id).unwrap().len(), 1);
    assert!(store.list_in(&doc, &f.rounds[1].id).unwrap().is_empty());

    // The active document in Rust is the saved file.
    let active = w.state.with_active(|d, _| d.source_hash.clone()).unwrap();
    assert_eq!(active, sha256_hex(V2.as_bytes()));
}

#[test]
fn a_changed_working_file_is_refused_with_conflict_and_nothing_changes() {
    let w = world("imp-conflict");
    let shown = w.open();
    fs::write(w.working(), "edited elsewhere\n").unwrap();
    let before = tree(&w.t.0);
    let e = w.import(V2.as_bytes(), &shown).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert_eq!(tree(&w.t.0), before);
}

#[test]
fn a_file_equal_to_the_current_version_is_refused() {
    let w = world("imp-same");
    let shown = w.open();
    let before = tree(&w.t.0);
    let e = w.import(V1.as_bytes(), &shown).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    assert!(e.message.contains("same as the current version"));
    assert_eq!(tree(&w.t.0), before);

    let c = import::candidate(
        &w.root,
        &w.project,
        "doc.md",
        "x.md".into(),
        V1.as_bytes(),
        T2,
    )
    .unwrap();
    assert!(c.same_as_active);
    let c = import::candidate(
        &w.root,
        &w.project,
        "doc.md",
        "x.md".into(),
        V2.as_bytes(),
        T2,
    )
    .unwrap();
    assert!(!c.same_as_active);
    assert_eq!(
        (c.bytes, c.hash),
        (V2.len() as u64, sha256_hex(V2.as_bytes()))
    );
}

#[test]
fn a_picked_file_over_10_mib_or_not_utf8_fails_with_the_open_errors() {
    let t = Temp::new("imp-read");
    let big = t.file("big.md", &vec![b'a'; 10 * 1024 * 1024 + 1]);
    assert_eq!(
        import::read_candidate(&big).unwrap_err().kind,
        ErrorKind::TooLarge
    );
    let bad = t.file("bad.md", &[0xff, 0xfe, b'x']);
    assert_eq!(
        import::read_candidate(&bad).unwrap_err().kind,
        ErrorKind::NotUtf8
    );
    let ok = t.file("ok.md", V2.as_bytes());
    assert_eq!(
        import::read_candidate(&ok).unwrap(),
        ("ok.md".into(), V2.as_bytes().to_vec())
    );
}

#[test]
fn working_text_that_is_not_a_version_is_pinned_before_the_import_replaces_it() {
    let w = world("imp-pin");
    fs::write(w.working(), "# T\n\nEdited on disk.\n").unwrap();
    let shown = w.open(); // what the user saw, with that edit in it
    w.import(V2.as_bytes(), &shown).unwrap();
    let f = w.index();
    let origins: Vec<_> = f.versions.iter().map(|v| v.origin).collect();
    assert_eq!(
        origins,
        [
            VersionOrigin::Added,
            VersionOrigin::Pinned,
            VersionOrigin::Imported
        ]
    );
    assert_eq!(
        fs::read(w.vdir().join(&f.versions[1].snapshot_path)).unwrap(),
        b"# T\n\nEdited on disk.\n"
    );
}

#[test]
fn permissions_and_line_endings_of_the_new_bytes_are_kept_exactly() {
    let w = world("imp-mode");
    fs::set_permissions(w.working(), fs::Permissions::from_mode(0o640)).unwrap();
    let crlf = b"# T\r\n\r\nNew text\r\nno final newline";
    let shown = w.open();
    w.import(crlf, &shown).unwrap();
    assert_eq!(fs::read(w.working()).unwrap(), crlf);
    assert_eq!(
        fs::metadata(w.working()).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let f = w.index();
    assert_eq!(
        fs::read(w.vdir().join(&f.versions[1].snapshot_path)).unwrap(),
        crlf
    );
}

fn pending(rel: &str, bytes: &[u8]) -> Pending {
    Pending {
        relative_path: rel.into(),
        bytes: bytes.to_vec(),
        hash: sha256_hex(bytes),
    }
}

#[test]
fn the_pending_file_is_replaced_by_a_new_pick_and_must_match_document_and_hash() {
    let w = world("imp-pending");
    let s = &w.state;
    let e = s.pending_for("doc.md", &sha256_hex(b"x")).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid, "nothing pending");

    s.set_pending(Some(pending("doc.md", b"one"))).unwrap();
    s.set_pending(Some(pending("doc.md", b"two"))).unwrap();
    assert_eq!(
        s.pending_for("doc.md", &sha256_hex(b"two")).unwrap().bytes,
        b"two"
    );
    assert_eq!(
        s.pending_for("doc.md", &sha256_hex(b"one"))
            .unwrap_err()
            .kind,
        ErrorKind::Invalid,
        "the first pick is gone"
    );
    assert_eq!(
        s.pending_for("other.md", &sha256_hex(b"two"))
            .unwrap_err()
            .kind,
        ErrorKind::Invalid
    );
    // A cancelled pick, or leaving the project, leaves nothing pending.
    s.set_pending(None).unwrap();
    assert!(s.pending_for("doc.md", &sha256_hex(b"two")).is_err());
    s.set_pending(Some(pending("doc.md", b"two"))).unwrap();
    s.set_project(None).unwrap();
    assert!(s.pending_for("doc.md", &sha256_hex(b"two")).is_err());
}

#[test]
fn a_quick_open_file_or_another_document_cannot_be_imported_into() {
    let w = world("imp-scope");
    let shown = w.open();
    assert_eq!(
        w.state
            .import_active("other.md", V2.as_bytes(), &shown, &w.backups, T2)
            .unwrap_err()
            .kind,
        ErrorKind::Invalid
    );
    let quick = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    w.state.set(quick).unwrap();
    assert_eq!(
        w.import(V2.as_bytes(), &shown).unwrap_err().kind,
        ErrorKind::Invalid
    );
    assert_eq!(fs::read(w.working()).unwrap(), V1.as_bytes());
}

/// After a failure, the old bytes are still in a snapshot, and the working file holds the old or the new bytes.
fn no_bytes_lost(w: &World, working_is: &str) {
    let f = w.index();
    assert_eq!(
        fs::read(w.vdir().join(&f.versions[0].snapshot_path)).unwrap(),
        V1.as_bytes()
    );
    assert_eq!(fs::read_to_string(w.working()).unwrap(), working_is);
}

#[test]
fn a_failure_writing_the_new_snapshot_changes_nothing() {
    let w = world("imp-fail3");
    let shown = w.open();
    // The snapshot's name is taken by a folder.
    let name = format!("v0002-{}.md", &sha256_hex(V2.as_bytes())[..8]);
    fs::create_dir(w.vdir().join(&name)).unwrap();
    assert_eq!(
        w.import(V2.as_bytes(), &shown).unwrap_err().kind,
        ErrorKind::Io
    );
    no_bytes_lost(&w, V1);
    assert_eq!(w.index().versions.len(), 1);
}

#[test]
fn a_failure_writing_the_working_file_leaves_it_old_and_the_index_alone() {
    let w = world("imp-fail4");
    let shown = w.open();
    // A project keeps its backups in the project, and here that folder's name is taken by a file.
    let blocked = w.root.join(".review-workspace/backups");
    assert!(!blocked.exists());
    fs::write(&blocked, b"a file").unwrap();
    let e = w
        .state
        .import_active("doc.md", V2.as_bytes(), &shown, &w.backups, T2)
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Io);
    no_bytes_lost(&w, V1);
    assert_eq!(
        w.index().versions.len(),
        1,
        "the index still names only version 1"
    );
    assert_eq!(w.index().rounds[0].state, RoundState::Open);
}

#[test]
fn a_failure_writing_the_index_loses_nothing_and_the_next_pin_makes_the_new_bytes_a_version() {
    let w = world("imp-fail5");
    let shown = w.open();
    // The index cannot be written: its temp name is taken by a folder.
    let blocker = w
        .vdir()
        .join(format!(".index.json.tmp-{}", std::process::id()));
    fs::create_dir(&blocker).unwrap();
    assert_eq!(
        w.import(V2.as_bytes(), &shown).unwrap_err().kind,
        ErrorKind::Io
    );
    no_bytes_lost(&w, V2);
    assert_eq!(w.index().versions.len(), 1);

    // The working file holds the new bytes and the unused snapshot exists. The next pin names them.
    fs::remove_dir(&blocker).unwrap();
    let (f, v) = versions::pin_working(&w.root, &w.project, "doc.md", T2).unwrap();
    assert_eq!(v.version_number, 2);
    assert_eq!(v.origin, VersionOrigin::Pinned);
    assert_eq!(f.active_version_id, v.id);
    assert_eq!(
        fs::read(w.vdir().join(&v.snapshot_path)).unwrap(),
        V2.as_bytes()
    );
    assert_eq!(
        f.rounds.len(),
        1,
        "no round change: the import did not finish"
    );
}

#[test]
fn bytes_of_an_older_version_are_refused_so_its_round_and_comments_stay_reachable() {
    let w = world("imp-older");
    w.comment("beta", "round one comment");
    let shown = w.open();
    w.import(V2.as_bytes(), &shown).unwrap();
    let shown = w.open();
    let before = tree(&w.t.0);

    let e = w.import(V1.as_bytes(), &shown).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Invalid);
    assert!(e.message.contains("same as version 1"), "{}", e.message);
    assert_eq!(tree(&w.t.0), before, "nothing was written");

    // Version 1 still reads as round one, with its comment.
    let f = w.index();
    let round = versions::round_of(&f, &f.versions[0]).unwrap();
    let doc = open_in_project(&w.root, &w.project, "doc.md").unwrap();
    let n = w
        .store
        .for_scope(&w.scope())
        .list_in(&doc, &round.id)
        .unwrap()
        .len();
    assert_eq!((round.id.clone(), n), (f.rounds[0].id.clone(), 1));
}
