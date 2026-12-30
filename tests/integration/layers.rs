//! That each layer only knows what `docs/architecture.md` says.

use std::fs;
use std::path::{Path, PathBuf};

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().map(|one| one.unwrap().path());
    entries
        .flat_map(|path| {
            if path.is_dir() {
                files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

/// The files with that part in their path, and what each one says.
fn sources(part: &str) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let all = files(&root).into_iter().filter_map(|path| {
        let name = path.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/");
        let is_one = format!("/{name}").contains(part) && name.ends_with(".rs");
        is_one.then(|| (name, fs::read_to_string(path).unwrap()))
    });
    let all: Vec<_> = all.collect();
    assert!(!all.is_empty(), "{part}");
    all
}

fn check(part: &str, forbidden: &[&str]) {
    for (name, text) in sources(part) {
        for one in forbidden {
            assert!(!text.contains(one), "{name} knows {one}");
        }
    }
}

const WEB: [&str; 6] = [
    "axum",
    "shared::Request",
    "Response",
    "types::caller",
    "types::fields",
    "presentation",
];
const DATABASE: [&str; 2] = ["crate::infrastructure", "sea_orm"];

#[test]
fn the_rules_know_nothing_of_the_web_nor_of_the_database() {
    for part in ["/domain.rs", "/domain/", "transactions/search.rs"] {
        check(part, &WEB);
        check(part, &DATABASE);
    }
}

#[test]
fn the_use_cases_know_nothing_of_the_web_nor_write_queries() {
    check("/application.rs", &WEB);
    check("/application.rs", &["sea_orm", "SELECT "]);
}

#[test]
fn the_handlers_do_not_ask_the_database() {
    check("/presentation.rs", &["sea_orm", ".run(", ".change("]);
}

/// What SeaORM does not know how to write goes in `database/query.rs`, and nothing is written by hand.
#[test]
fn seaorm_writes_every_query() {
    let by_hand = [
        "Expr::cust(",
        "cust_with",
        "\"SELECT ",
        "\"INSERT ",
        "\"UPDATE ",
        "\"DELETE ",
    ];
    check("/modules/", &by_hand);
    check("/database/query.rs", &by_hand);
    check("/database/transaction.rs", &by_hand);
}

#[test]
fn only_a_few_files_know_that_this_is_cloudflare() {
    let known = [
        "bootstrap/worker.rs",
        "config/environment.rs",
        "infrastructure/database/cloudflare.rs",
        "infrastructure/observability/tracing.rs",
        "infrastructure/security/limiter.rs",
        "infrastructure/security/password_object.rs",
    ];
    for (name, text) in sources("/") {
        let is_known = known.contains(&name.as_str());
        assert_eq!(text.contains("use worker::"), is_known, "{name}");
    }
}
