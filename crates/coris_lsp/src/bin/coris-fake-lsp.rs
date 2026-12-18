//! `coris-fake-lsp --script <file.json>`: the scripted fake language server
//! of `coris_lsp::testing` over stdio, for the process tests.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let script = args
        .iter()
        .position(|a| a == "--script")
        .and_then(|i| args.get(i + 1))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<coris_lsp::testing::Script>(&text).ok())
        .unwrap_or_default();
    for line in &script.stderr {
        eprintln!("{line}");
    }
    coris_lsp::testing::run(&script, std::io::stdin(), std::io::stdout());
}
