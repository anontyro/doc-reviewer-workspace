//! Quotes that cross blocks: resolving, limits and the prompt (F4 spec D24 to D27).
use llm_review_workspace_lib::document::sha256_hex;
use llm_review_workspace_lib::domain::anchor::{Anchor, AnchorConfidence};
use llm_review_workspace_lib::domain::entities::{
    Annotation, AnnotationAction, AnnotationId, AnnotationStatus, RoundId,
};
use llm_review_workspace_lib::feedback::{build_feedback, FeedbackInput};
use llm_review_workspace_lib::markdown::resolve_anchor;
use llm_review_workspace_lib::store::annotations::view;
use serde_json::Value;
use std::{fs, path::PathBuf};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures")
}
fn source() -> String {
    fs::read_to_string(dir().join("anchors/multi-block.md")).unwrap()
}

#[test]
fn every_case_resolves_to_the_listed_outcome_and_source_slice() {
    let src = source();
    let data: Value =
        serde_json::from_slice(&fs::read(dir().join("anchors/multi-block.json")).unwrap()).unwrap();
    for c in data["cases"].as_array().unwrap() {
        let id = c["id"].as_str().unwrap();
        let t = |k: &str| c[k].as_str().unwrap();
        let got = resolve_anchor(&src, t("exact"), t("prefix"), t("suffix"));
        let e = &c["expected"];
        let want = match e["confidence"].as_str().unwrap() {
            "resolved" => AnchorConfidence::Resolved,
            "ambiguous" => AnchorConfidence::Ambiguous,
            _ => AnchorConfidence::Orphaned,
        };
        assert_eq!(got.confidence, want, "{id}");
        assert_eq!(
            got.candidates as u64,
            e["candidates"].as_u64().unwrap(),
            "{id}"
        );
        match e["source_text"].as_str() {
            Some(text) => {
                let r = got.source_range.unwrap_or_else(|| panic!("{id}: no range"));
                assert_eq!(&src[r.start as usize..r.end as usize], text, "{id}");
                let path: Vec<String> = e["heading_path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_string())
                    .collect();
                assert_eq!(got.heading_path, Some(path), "{id}");
            }
            None => assert_eq!(got.source_range, None, "{id}: a range was guessed"),
        }
    }
}

fn paragraphs(n: usize, each: usize) -> (String, Vec<String>) {
    let texts: Vec<String> = (0..n)
        .map(|i| format!("P{i:02}{}", "x".repeat(each.saturating_sub(3))))
        .collect();
    (texts.join("\n\n") + "\n", texts)
}

#[test]
fn twenty_blocks_resolve_and_twenty_one_are_refused() {
    let (src, t) = paragraphs(25, 10);
    let twenty = t[..20].join("\n");
    let r = resolve_anchor(&src, &twenty, "", "");
    assert_eq!(r.confidence, AnchorConfidence::Resolved);
    assert!(r.source_range.is_some());
    let twenty_one = t[..21].join("\n");
    let r = resolve_anchor(&src, &twenty_one, "", "");
    assert_eq!(
        (r.confidence, r.source_range),
        (AnchorConfidence::Orphaned, None)
    );
}

#[test]
fn ten_thousand_characters_resolve_and_one_more_is_refused() {
    // Three paragraphs, so the quote joins them with two newlines.
    let each = 3_333; // 3 x 3,333 + 2 newlines = 10,001
    let (src, t) = paragraphs(3, each);
    let all = t.join("\n");
    assert_eq!(all.chars().count(), 10_001);
    let r = resolve_anchor(&src, &all, "", "");
    assert_eq!(r.confidence, AnchorConfidence::Orphaned);
    // One character less is inside the limit.
    let (src, t) = paragraphs(3, 3_332);
    let all = t.join("\n");
    assert_eq!(all.chars().count(), 9_998);
    assert_eq!(
        resolve_anchor(&src, &all, "", "").confidence,
        AnchorConfidence::Resolved
    );
    let (src, t) = paragraphs(2, 5_000);
    assert_eq!(t.join("\n").chars().count(), 10_001);
    assert_eq!(
        resolve_anchor(&src, &t.join("\n"), "", "").confidence,
        AnchorConfidence::Orphaned
    );
}

#[test]
fn single_block_answers_do_not_change_when_other_blocks_are_alike() {
    // The same sentence ends one block and starts the next. A quote with no newline still sees two places.
    let src = "# T\n\nend here.\n\nend here. more\n";
    let r = resolve_anchor(src, "end here.", "", "");
    assert_eq!(
        (r.confidence, r.candidates),
        (AnchorConfidence::Ambiguous, 2)
    );
    let r = resolve_anchor(src, "end here.\nend here.", "", "");
    assert_eq!(
        (r.confidence, r.candidates),
        (AnchorConfidence::Resolved, 1)
    );
}

#[test]
fn a_comment_stored_before_multi_block_support_loads_and_resolves_as_before() {
    // The stored shape is unchanged: one `exact`, and it never held a newline.
    let src = "# Doc\n\nOnly once here.\n";
    let json = serde_json::json!({
        "schema_version": "1.0.0", "id": "rev_0001", "round_id": "rnd_0001", "action_type": "comment",
        "text": "old", "status": "open", "created_at": "2026-11-20T10:00:00Z", "updated_at": "2026-11-20T10:00:00Z",
        "anchor": { "exact": "Only once here.", "prefix": "", "suffix": "", "heading_path": ["Doc"],
                     "source_range": {"start": 7, "end": 22}, "source_hash": sha256_hex(src.as_bytes()),
                     "confidence": "resolved" }
    });
    let a: Annotation = serde_json::from_value(json).unwrap();
    let v = view(src, &sha256_hex(src.as_bytes()), a);
    assert_eq!(v.current.confidence, AnchorConfidence::Resolved);
    assert!(!v.stale);
}

fn comment(id: &str, exact: &str, heading: &[&str], text: &str, hash: &str) -> Annotation {
    Annotation {
        schema_version: "1.0.0".into(),
        id: AnnotationId::try_from(id.to_string()).unwrap(),
        round_id: RoundId::try_from("rnd_0001".to_string()).unwrap(),
        action_type: AnnotationAction::Comment,
        text: text.into(),
        replacement_text: None,
        anchor: Anchor {
            exact: exact.into(),
            prefix: String::new(),
            suffix: String::new(),
            heading_path: heading.iter().map(|s| s.to_string()).collect(),
            source_range: None,
            source_hash: hash.into(),
            confidence: AnchorConfidence::Resolved,
        },
        status: AnnotationStatus::Open,
        created_at: "2026-12-03T10:00:00Z".into(),
        updated_at: "2026-12-03T10:00:00Z".into(),
    }
}

#[test]
fn the_prompt_shows_a_multi_line_quote_in_its_own_fence_with_lines_from_first_to_last() {
    let src = source();
    let hash = sha256_hex(src.as_bytes());
    let views = vec![
        view(
            &src,
            &hash,
            comment(
                "rev_0001",
                "one\nBravo two\nCharlie three",
                &["Plan", "Steps"],
                "Merge these three steps into one.",
                &hash,
            ),
        ),
        view(
            &src,
            &hash,
            comment(
                "rev_0002",
                "```x``` now.\nThen stop.",
                &["Repeat"],
                "Shorten.",
                &hash,
            ),
        ),
    ];
    let out = build_feedback(&FeedbackInput {
        name: "multi-block.md",
        version_id: &format!("ver_{}", &hash[..16]),
        source_hash: &hash,
        source: &src,
        annotations: &views,
    });
    let expected = fs::read_to_string(dir().join("export/multi-block.expected.md")).unwrap();
    assert_eq!(out, expected);
}

#[test]
fn a_hard_line_break_inside_one_block_is_one_place_not_two() {
    // The break reads as a newline inside the block. It must not also be counted as a quote that crosses blocks.
    let src = "# T\n\nfirst line\\\nsecond line\n\nnext block\n";
    let r = resolve_anchor(src, "first line\nsecond line", "", "");
    assert_eq!(
        (r.confidence, r.candidates),
        (AnchorConfidence::Resolved, 1)
    );
    let r = resolve_anchor(src, "second line\nnext block", "", "");
    assert_eq!(
        (r.confidence, r.candidates),
        (AnchorConfidence::Resolved, 1)
    );
}
