//! Repeated text, quoted headings, and comments read on a later version (F4 spec D22, AT-07).
//! Reads fixtures/anchors/cases.json, which the web fixture test reads too.
use llm_review_workspace_lib::document::{open_path, sha256_hex};
use llm_review_workspace_lib::domain::anchor::{Anchor, AnchorConfidence};
use llm_review_workspace_lib::domain::entities::{
    Annotation, AnnotationAction, AnnotationId, AnnotationStatus, RoundId,
};
use llm_review_workspace_lib::feedback::{build_feedback, FeedbackInput};
use llm_review_workspace_lib::markdown::resolve_anchor;
use llm_review_workspace_lib::store::annotations::view;
use llm_review_workspace_lib::store::Store;
use serde_json::Value;
use std::{fs, path::PathBuf};

mod common;
use common::Temp;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/anchors")
}
fn read(name: &str) -> String {
    fs::read_to_string(dir().join(name)).unwrap()
}
fn data() -> Value {
    serde_json::from_str(&read("cases.json")).unwrap()
}
fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap().to_string()
}
fn confidence(name: &str) -> AnchorConfidence {
    match name {
        "resolved" => AnchorConfidence::Resolved,
        "ambiguous" => AnchorConfidence::Ambiguous,
        _ => AnchorConfidence::Orphaned,
    }
}

/// A comment on `selected` made while the file had the hash `made_on`.
fn comment(c: &Value, made_on: &str) -> Annotation {
    Annotation {
        schema_version: "1.0.0".into(),
        id: AnnotationId::try_from("rev_0001".to_string()).unwrap(),
        round_id: RoundId::try_from("rnd_0001".to_string()).unwrap(),
        action_type: AnnotationAction::Comment,
        text: "check".into(),
        replacement_text: None,
        anchor: Anchor {
            exact: s(c, "selected"),
            prefix: s(c, "prefix"),
            suffix: s(c, "suffix"),
            heading_path: vec!["Doc".into()],
            source_range: None,
            source_hash: made_on.into(),
            confidence: AnchorConfidence::Resolved,
        },
        status: AnnotationStatus::Open,
        created_at: "2026-12-03T10:00:00Z".into(),
        updated_at: "2026-12-03T10:00:00Z".into(),
    }
}

fn prompt(name: &str, source: &str, v: llm_review_workspace_lib::store::AnnotationView) -> String {
    let hash = sha256_hex(source.as_bytes());
    build_feedback(&FeedbackInput {
        name,
        version_id: &format!("ver_{}", &hash[..16]),
        source_hash: &hash,
        source,
        annotations: &[v],
    })
}

/// The warning sentence the export must carry for a confidence.
fn wording(warning: Option<&str>, candidates: u64) -> Option<String> {
    match warning? {
        "ambiguous" => Some(format!("matches {candidates} places")),
        _ => Some("not found in the current document".into()),
    }
}

#[test]
fn every_case_gives_its_outcome_and_the_export_says_so() {
    for c in data()["cases"].as_array().unwrap() {
        let id = s(c, "id");
        let source = read(&s(c, "file"));
        let e = &c["expected"];
        let got = resolve_anchor(&source, &s(c, "selected"), &s(c, "prefix"), &s(c, "suffix"));
        assert_eq!(
            got.confidence,
            confidence(e["confidence"].as_str().unwrap()),
            "{id}"
        );
        assert_eq!(
            got.candidates as u64,
            e["candidates"].as_u64().unwrap(),
            "{id}"
        );
        // A confident answer only for exactly one match, and never a range for the others.
        assert_eq!(got.source_range.is_some(), got.candidates == 1, "{id}");

        let hash = sha256_hex(source.as_bytes());
        let out = prompt("doc.md", &source, view(&source, &hash, comment(c, &hash)));
        match wording(e["warning"].as_str(), e["candidates"].as_u64().unwrap()) {
            Some(w) => assert!(out.contains("WARNING") && out.contains(&w), "{id}: {out}"),
            None => assert!(
                !out.contains("WARNING") && out.contains("Source lines:"),
                "{id}: {out}"
            ),
        }
    }
}

#[test]
fn a_comment_made_on_version_one_is_resolved_on_version_two_only_when_it_has_one_match() {
    let (v1, v2) = (read("v1.md"), read("v2.md"));
    let (h1, h2) = (sha256_hex(v1.as_bytes()), sha256_hex(v2.as_bytes()));
    for c in data()["versions"].as_array().unwrap() {
        let id = s(c, "id");
        let on1 = resolve_anchor(&v1, &s(c, "selected"), &s(c, "prefix"), &s(c, "suffix"));
        assert_eq!(
            on1.confidence,
            confidence(c["v1"]["confidence"].as_str().unwrap()),
            "{id} on v1"
        );

        let seen = view(&v2, &h2, comment(c, &h1));
        let want = &c["v2"];
        assert_eq!(
            seen.current.confidence,
            confidence(want["confidence"].as_str().unwrap()),
            "{id}"
        );
        assert_eq!(
            seen.current.candidates as u64,
            want["candidates"].as_u64().unwrap(),
            "{id}"
        );
        assert!(seen.stale, "{id}: made on version 1, read on version 2");
        if seen.current.confidence != AnchorConfidence::Resolved {
            assert!(seen.current.source_range.is_none(), "{id}: never guessed");
        }
        // The export names the version it was written against, and warns the comment is from an earlier one.
        let out = prompt("plan.md", &v2, seen);
        assert!(out.contains(&format!("sha256 {h2}")), "{id}");
        assert!(out.contains("made on an earlier version"), "{id}");
        if let Some(w) = wording(
            want["warning"].as_str(),
            want["candidates"].as_u64().unwrap(),
        ) {
            assert!(out.contains(&w), "{id}");
        }
    }
}

#[test]
fn comments_are_resolved_the_same_after_a_restart() {
    let t = Temp::new("anchor-reopen");
    let (v1, v2) = (read("v1.md"), read("v2.md"));
    let file = t.file("plan.md", v1.as_bytes());
    let notes = t.0.join("comments");

    // First run: comment on a passage that is unique in version 1, then quit.
    let first = Store::new(notes.clone());
    let doc = open_path(&file).unwrap();
    first
        .create(
            &doc,
            "Launch is planned for May.",
            "",
            "",
            "check",
            "2026-12-03T10:00:00Z",
        )
        .unwrap();
    assert_eq!(
        first.list(&doc).unwrap()[0].current.confidence,
        AnchorConfidence::Resolved
    );
    drop(first);

    // Second run, same file: the same answer from the stored comment.
    let reopened = Store::new(notes.clone())
        .list(&open_path(&file).unwrap())
        .unwrap();
    assert_eq!(reopened[0].current.confidence, AnchorConfidence::Resolved);
    assert!(!reopened[0].stale);

    // The file is edited so the sentence appears twice, then the app is opened again: flagged, not moved.
    fs::write(&file, format!("{v1}\nLaunch is planned for May.\n")).unwrap();
    let later = Store::new(notes.clone())
        .list(&open_path(&file).unwrap())
        .unwrap();
    assert_eq!(later[0].current.confidence, AnchorConfidence::Ambiguous);
    assert!(later[0].stale && later[0].current.source_range.is_none());

    // And replaced by version 2, where it has one place again: found there, still marked as from an older file.
    fs::write(&file, v2.as_bytes()).unwrap();
    let on_v2 = Store::new(notes).list(&open_path(&file).unwrap()).unwrap();
    assert_eq!(on_v2[0].current.confidence, AnchorConfidence::Resolved);
    assert!(on_v2[0].stale);
}
