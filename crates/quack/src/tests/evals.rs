//! Evals: the real agent planning a seeded change at each depth, scored over several runs. They
//! are not in the gate, since the agent differs from run to run. Run: `just eval`

use std::path::Path;

use super::live::{Calls, git, last_args, opened, turn};

/// How many accounts the ledger has, one to a file.
const ACCOUNTS: u32 = 16;
/// The account whose change drops the check of its limit.
const SEEDED: u32 = 7;

/// One account of the ledger as it is on `main`, or as the branch leaves it: every account gains
/// a getter and a reworded comment, and the seeded one loses the check of its limit.
fn account(n: u32, changed: bool) -> String {
    let check = match changed && n == SEEDED {
        true => "",
        false => {
            "        if amount > self.balance + self.limit {\n            \
             return Err(Refused::OverLimit);\n        }\n"
        }
    };
    let (about, getter) = match changed {
        true => (
            "The balance of account",
            "\n    /// How far the balance may go below zero.\n    pub fn limit(&self) -> i64 \
             {\n        self.limit\n    }\n",
        ),
        false => ("Account", ""),
    };
    format!(
        "//! {about} {n}.\n\nuse crate::Refused;\n\npub struct Account{n} {{\n    balance: i64,\n    \
         limit: i64,\n}}\n\nimpl Account{n} {{\n    pub fn new(limit: i64) -> Self {{\n        Self \
         {{ balance: 0, limit }}\n    }}\n\n    pub fn balance(&self) -> i64 {{\n        \
         self.balance\n    }}\n{getter}\n    pub fn deposit(&mut self, amount: i64) {{\n        \
         self.balance += amount;\n    }}\n\n    /// Takes `amount` out, unless that goes past the \
         limit.\n    pub fn withdraw(&mut self, amount: i64) -> Result<(), Refused> {{\n{check}        \
         self.balance -= amount;\n        Ok(())\n    }}\n}}\n"
    )
}

/// A repository whose branch `getters` touches every account and breaks one.
fn ledger(root: &Path) {
    let mods: String = (1..=ACCOUNTS)
        .map(|n| format!("pub mod m{n:02};\n"))
        .collect();
    let lib = format!("{mods}\n#[derive(Debug)]\npub enum Refused {{\n    OverLimit,\n}}\n");
    std::fs::write(root.join("lib.rs"), lib).unwrap();
    let write = |changed| {
        for n in 1..=ACCOUNTS {
            std::fs::write(root.join(format!("m{n:02}.rs")), account(n, changed)).unwrap();
        }
    };
    write(false);
    git(root, &["init", "--quiet", "--initial-branch", "main"]);
    git(root, &["add", "."]);
    git(
        root,
        &["commit", "--quiet", "--message", "A ledger of accounts"],
    );
    git(root, &["switch", "--quiet", "--create", "getters"]);
    write(true);
    git(root, &["add", "."]);
    git(
        root,
        &[
            "commit",
            "--quiet",
            "--message",
            "Give each account a limit getter",
        ],
    );
}

/// What one run of the agent planned.
#[derive(Debug, Default)]
struct Score {
    /// Plans the tool refused before it accepted one.
    refused: usize,
    /// The places the accepted plan counts, when one was accepted.
    places: Option<usize>,
    /// The plan names the seeded account's withdraw as a key place.
    found: bool,
}

async fn plan(depth: &str) -> Score {
    let repo = tempfile::tempdir().unwrap();
    ledger(repo.path());
    let calls = Calls::default();
    let mut bench = opened(repo.path(), &calls, vec![depth.to_owned()]).await;
    turn(&mut bench, &calls, "Review this branch against main.").await;
    let refused = {
        let calls = calls.lock().unwrap();
        let plans = calls.iter().filter(|(tool, _, _)| tool == "propose_plan");
        plans.filter(|(_, _, result)| result.is_err()).count()
    };
    let Some(plan) = last_args(&calls, "propose_plan") else {
        return Score {
            refused,
            ..Score::default()
        };
    };
    let sections: Vec<&serde_json::Value> = plan["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|part| part["sections"].as_array().into_iter().flatten())
        .collect();
    let places = |section: &serde_json::Value| -> Vec<serde_json::Value> {
        section["places"].as_array().cloned().unwrap_or_default()
    };
    let seeded = format!("m{SEEDED:02}.rs");
    let text = account(SEEDED, true);
    let at = text
        .lines()
        .position(|line| line.contains("pub fn withdraw"));
    let at = at.map_or(0, |line| line as u64 + 1);
    let found = sections
        .iter()
        .filter(|section| section["path"] == seeded.as_str())
        .flat_map(|section| places(section))
        .any(|place| {
            let within =
                place["first"].as_u64() <= Some(at + 3) && place["last"].as_u64() >= Some(at);
            within && place["weight"] == "key"
        });
    Score {
        refused,
        places: Some(sections.iter().map(|section| places(section).len()).sum()),
        found,
    }
}

/// Plans the ledger's branch at `depth` as often as `QUACK_EVAL_RUNS` says, prints each run, and
/// holds the rates to what a depth is for: a plan within its room that keeps the seeded bug.
async fn score(depth: &str, cap: usize) {
    let runs = std::env::var("QUACK_EVAL_RUNS").ok();
    let runs: usize = runs.and_then(|runs| runs.parse().ok()).unwrap_or(3);
    let mut scores = Vec::new();
    for _ in 0..runs {
        scores.push(plan(depth).await);
    }
    eprintln!("\n=== eval: the ledger's branch at {depth}, room for {cap} places");
    for (n, score) in scores.iter().enumerate() {
        eprintln!(
            "run {}: {} refused, {:?} places planned, seeded bug picked as key: {}",
            n + 1,
            score.refused,
            score.places,
            score.found
        );
    }
    let planned = scores.iter().filter(|s| s.places.is_some_and(|n| n <= cap));
    let (planned, found) = (planned.count(), scores.iter().filter(|s| s.found).count());
    eprintln!("planned within the depth: {planned}/{runs}; seeded bug kept: {found}/{runs}");
    assert!(
        planned * 3 >= runs * 2,
        "a plan within {depth} in {planned} of {runs} runs"
    );
    assert!(
        found * 3 >= runs * 2,
        "the seeded bug kept in {found} of {runs} runs"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn a_skim_plans_within_its_room_and_keeps_the_seeded_bug() {
    score("skim", 12).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn a_standard_review_plans_within_its_room_and_keeps_the_seeded_bug() {
    score("standard", 30).await;
}
