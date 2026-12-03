//! The per-document version index (F4 decision D1). Rejected if it holds an unknown field, so a file from a newer
//! shape fails closed instead of being half read.
use super::entities::{DocumentId, DocumentVersion, ReviewRound, VersionId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `<project>/.review-workspace/versions/<document_id>/index.json`. The snapshots it names sit beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VersionsFile {
    pub schema_version: String,
    pub document_id: DocumentId,
    /// Always the newest snapshot (D3).
    pub active_version_id: VersionId,
    pub versions: Vec<DocumentVersion>,
    pub rounds: Vec<ReviewRound>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::{ExportSnapshot, RoundState, VersionOrigin};
    use crate::domain::schema_version::check_schema_version;
    use serde_json::Value;
    use std::{fs, path::Path};

    fn load(name: &str) -> Vec<(String, String, Value)> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/domain");
        let cases: Vec<Value> =
            serde_json::from_str(&fs::read_to_string(path.join(name)).unwrap()).unwrap();
        cases
            .into_iter()
            .map(|c| {
                (
                    c["name"].as_str().unwrap().to_string(),
                    c["type"].as_str().unwrap().to_string(),
                    c["value"].clone(),
                )
            })
            .collect()
    }

    fn accepted(kind: &str, value: &Value) -> bool {
        fn go<T: serde::de::DeserializeOwned>(v: &Value) -> bool {
            serde_json::from_value::<T>(v.clone()).is_ok()
        }
        match kind {
            "VersionsFile" => serde_json::from_value::<VersionsFile>(value.clone())
                .map(|t| check_schema_version(&t.schema_version).is_ok())
                .unwrap_or(false),
            "DocumentVersion" => go::<DocumentVersion>(value),
            "ReviewRound" => go::<ReviewRound>(value),
            "ExportSnapshot" => go::<ExportSnapshot>(value),
            other => panic!("not a version type: {other}"),
        }
    }

    const KINDS: [&str; 4] = [
        "VersionsFile",
        "DocumentVersion",
        "ReviewRound",
        "ExportSnapshot",
    ];

    #[test]
    fn every_valid_fixture_is_read_and_every_invalid_one_is_refused() {
        for (name, kind, value) in load("valid.json") {
            if KINDS.contains(&kind.as_str()) {
                assert!(accepted(&kind, &value), "should accept: {name}");
            }
        }
        let mut refused = 0;
        for (name, kind, value) in load("invalid.json") {
            if KINDS.contains(&kind.as_str()) {
                assert!(!accepted(&kind, &value), "should refuse: {name}");
                refused += 1;
            }
        }
        assert!(
            refused >= 8,
            "the invalid fixtures for these types went missing"
        );
    }

    /// The JSON schema cannot compare versions, so the reader's version check is what refuses a newer file.
    #[test]
    fn a_newer_major_version_is_refused() {
        let (_, _, value) = load("valid.json")
            .into_iter()
            .find(|(n, _, _)| n == "VersionsFile valid")
            .unwrap();
        assert!(accepted("VersionsFile", &value));
        let mut newer = value;
        newer["schema_version"] = Value::String("2.0.0".into());
        assert!(!accepted("VersionsFile", &newer));
    }

    #[test]
    fn the_fixture_holds_two_versions_and_two_rounds_with_real_values() {
        let (_, _, value) = load("valid.json")
            .into_iter()
            .find(|(n, _, _)| n == "VersionsFile valid")
            .unwrap();
        let file: VersionsFile = serde_json::from_value(value).unwrap();
        assert_eq!(file.versions.len(), 2);
        assert_eq!(file.versions[1].origin, VersionOrigin::Imported);
        assert_eq!(file.rounds[0].state, RoundState::Completed);
        assert_eq!(file.rounds[1].state, RoundState::Open);
        assert_eq!(file.active_version_id, file.versions[1].id);
    }
}
