//! Migrations follow expand-and-contract (spec 6.10, decision 0039).
//!
//! The server migrates on start, so for a while the previous release's nodes run against the
//! new schema. A migration may therefore only expand: add tables, columns with defaults or
//! nullable, indexes, functions. A statement that takes something the previous release may
//! still use away (a drop, a rename, a type change, a new `NOT NULL`) belongs to a later
//! release, once nothing uses it, and says so on the line before it with `-- contract:` and the
//! release that stopped using it. Migrations from before the first deployment are exempt.
//!
//! It also raises `schema_floor`, the oldest release that can use the database, so that an
//! older one refuses it (decision 0200).
//!
//! sqlx itself refuses a released migration that was changed, by its checksum.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

/// The last migration from before the first deployment (Phase 1 step 15).
const BEFORE_RELEASE: &str = "20261123000001";

/// Statements that take away something the previous release may still use.
const CONTRACTING: &[&str] = &[
    "DROP TABLE",
    "DROP COLUMN",
    "DROP TYPE",
    "DROP VIEW",
    "DROP FUNCTION",
    "DROP SCHEMA",
    "DROP TRIGGER",
    "DROP POLICY",
    "RENAME",
    "SET NOT NULL",
    "SET DATA TYPE",
    "TRUNCATE",
];

/// The contracting statements in `sql` that no `-- contract:` line vouches for, as (line,
/// text).
fn unvouched(sql: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut vouched = false;
    for (n, line) in sql.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(comment) = trimmed.strip_prefix("--") {
            if comment.trim_start().starts_with("contract:") {
                vouched = true;
            }
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        let contracts = CONTRACTING.iter().any(|s| upper.contains(s))
            || (upper.contains("ALTER COLUMN") && upper.contains(" TYPE "));
        if contracts && !vouched {
            found.push((n + 1, trimmed.to_owned()));
        }
        if !trimmed.is_empty() && trimmed.ends_with(';') {
            vouched = false;
        }
    }
    found
}

#[test]
fn the_check_finds_contracting_statements() {
    assert_eq!(
        unvouched("ALTER TABLE t ADD COLUMN c text;\nCREATE INDEX i ON t (c);\n"),
        []
    );
    let found = unvouched(
        "ALTER TABLE t DROP COLUMN c;\nALTER TABLE t RENAME TO u;\nALTER TABLE t ALTER COLUMN c TYPE bigint;\nALTER TABLE t ALTER COLUMN c SET NOT NULL;\n",
    );
    assert_eq!(found.len(), 4, "{found:?}");
    // A note vouches for the next statement only, however many lines it has.
    let found = unvouched(
        "-- contract: unused since 1.3\nALTER TABLE t\n    DROP COLUMN c;\nDROP TABLE old;\n",
    );
    assert_eq!(found, [(4, "DROP TABLE old;".to_owned())]);
}

#[test]
fn migrations_are_ordered_and_only_expand() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(
        names.iter().any(|n| n.starts_with(BEFORE_RELEASE)),
        "the baseline migration is missing"
    );
    let mut last = String::new();
    for name in &names {
        let (version, rest) = name.split_once('_').expect("VERSION_name.sql");
        assert!(
            version.len() == 14 && version.bytes().all(|b| b.is_ascii_digit()),
            "{name}: the version must be 14 digits"
        );
        assert!(
            rest.strip_suffix(".sql")
                .is_some_and(|stem| !stem.is_empty()
                    && stem
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')),
            "{name}: the name must be lower case words and end in .sql"
        );
        assert!(version > last.as_str(), "{name}: versions must increase");
        last = version.to_owned();
        if version > BEFORE_RELEASE {
            let sql = std::fs::read_to_string(dir.join(name)).unwrap();
            let found = unvouched(&sql);
            assert!(
                found.is_empty(),
                "{name} contracts the schema without a `-- contract:` note (spec 6.10): {found:?}"
            );
            assert!(
                !sql.contains("-- contract:") || sql.contains("UPDATE schema_floor SET release"),
                "{name} contracts the schema and does not raise `schema_floor` (decision 0200)"
            );
        }
    }
}
