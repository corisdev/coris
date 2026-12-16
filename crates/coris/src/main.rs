use coris_workspace::updates;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    // Answered before any UI code (`045` contracts/update-helper.md).
    match first.as_deref().and_then(|a| a.to_str()) {
        Some("--update-helper") => {
            if let Some(pending) = args.next() {
                updates::run_helper(std::path::Path::new(&pending));
            }
            return;
        }
        Some("--version") => {
            println!("coris {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        // A start by the helper: the swap is done.
        Some(updates::AFTER_UPDATE_ARG) => return coris_ui::run(None, true),
        _ => {}
    }
    updates::wait_for_swap(&updates::UpdateDir::new(&coris_workspace::user_data_dir()));
    // `coris [folder | file.coris-workspace]`
    coris_ui::run(first.map(Into::into), false);
}
