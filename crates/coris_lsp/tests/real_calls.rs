//! SC-004 of `specs/078-peek-call-hierarchy`: the callers rust-analyzer
//! lists are the direct calls, and only those. By hand, with
//! `CORIS_RUST_ANALYZER=<path>` or `rust-analyzer` in the PATH.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use coris_lsp::calls::Direction;
use coris_lsp::plan::plan;
use coris_lsp::{Launcher, Registry};
use coris_settings::{LspFolderSettings, LspServerSettings, LspSettings};
use futures::executor::block_on;

const SHOP: &str = "\
//! `refund` gives money back.
use crate::till::{Card, Pay, refund};

pub fn order(card: &Card) {
    refund(1);
    // refund(2) is not called here.
    refund(3);
    settle(card);
}

pub fn settle(with: &dyn Pay) {
    with.pay();
}

pub fn count(n: u32) -> u32 {
    if n == 0 { 0 } else { count(n - 1) }
}
";

const TILL: &str = "\
pub trait Pay {
    fn pay(&self);
}

pub struct Card;

impl Pay for Card {
    fn pay(&self) {
        refund(0);
    }
}

pub fn refund(_cents: u32) {}

pub fn unused() {}
";

const LIB: &str = "\
pub mod shop;
pub mod till;

pub fn day() {
    shop::order(&till::Card);
    shop::count(3);
}
";

/// The callers, each with its lines.
type Wanted = &'static [(&'static str, &'static [u32])];

/// The callers of `name`, declared in `file`: each with its lines, from 1.
fn callers(registry: &Registry, file: &Path, name: &str) -> Option<BTreeSet<(String, Vec<u32>)>> {
    let text = std::fs::read_to_string(file).unwrap();
    let at = text.find(&format!("fn {name}(")).unwrap() + 3;
    let function = block_on(registry.call_hierarchy(file, at)?).ok()??;
    assert_eq!(function.name, name);
    let found = block_on(registry.calls(&function, Direction::Callers)?).ok()?;
    let calls = found.calls.into_iter();
    Some(
        calls
            .map(|c| (c.name, c.places.iter().map(|p| p.line).collect()))
            .collect(),
    )
}

#[test]
#[ignore = "runs rust-analyzer"]
fn rust_analyzer_lists_the_direct_calls_only() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let manifest = "[package]\nname = \"till\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
    std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
    let write = |name: &str, text: &str| {
        let path = root.join("src").join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    write("lib.rs", LIB);
    let (shop, till) = (write("shop.rs", SHOP), write("till.rs", TILL));

    let program = std::env::var("CORIS_RUST_ANALYZER").unwrap_or("rust-analyzer".into());
    let mut settings = LspSettings::default();
    settings.folders.insert(
        coris_settings::folder_key(&root),
        LspFolderSettings {
            enabled: true,
            ..Default::default()
        },
    );
    settings.servers.insert(
        "rust-analyzer".into(),
        LspServerSettings {
            path: Some(program),
            ..Default::default()
        },
    );
    let env = std::env::vars_os().collect();
    let mut registry = Registry::new(env, root.join(".data"), Launcher::Process);
    let mut events = registry.take_events().unwrap();
    registry.apply(plan(&root, &settings, true));
    registry.open(&shop, SHOP);
    registry.open(&till, TILL);

    let expected: [(&Path, &str, Wanted); 6] = [
        (&till, "refund", &[("order", &[5, 7]), ("pay", &[9])]),
        (&till, "pay", &[("settle", &[12])]),
        (&till, "unused", &[]),
        (&shop, "order", &[("day", &[5])]),
        (&shop, "settle", &[("order", &[8])]),
        (&shop, "count", &[("count", &[16]), ("day", &[6])]),
    ];
    // It answers with less until it has read the crate.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while let Ok(event) = events.try_recv() {
            registry.handle(event);
        }
        let found = expected.map(|(file, name, _)| callers(&registry, file, name));
        let wanted = expected.map(|(_, _, calls)| {
            let calls = calls.iter();
            Some(calls.map(|(n, l)| ((*n).to_owned(), l.to_vec())).collect())
        });
        if found == wanted {
            return;
        }
        if Instant::now() > deadline {
            assert_eq!(found, wanted, "{:?}", registry.states());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
