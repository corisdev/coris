//! The libraries of `coris_project::diagram` stay inside it (Principle V):
//! no public item names them, and no other file uses the drawing one.

use std::path::{Path, PathBuf};

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn public_items_never_name_the_libraries() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut offenders = Vec::new();
    for file in ["diagram.rs", "diagram/blocks.rs"] {
        let text = std::fs::read_to_string(src.join(file)).unwrap();
        for (start, _) in text.match_indices("pub ") {
            // From the item to its body: the signature, or the field.
            let rest = &text[start..];
            let signature = &rest[..rest.find(['{', ';']).unwrap_or(rest.len())];
            // `Cancel` wraps its handle; the field is not public.
            let signature = signature.replace("struct Cancel(OperationControl)", "");
            for name in [
                "merman",
                "markdown::",
                "Node",
                "OperationControl",
                "RuntimePolicy",
                "RenderError",
                "ThemeSelection",
                "Svg",
            ] {
                if signature.contains(name) {
                    offenders.push(signature.clone());
                }
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:?}");
}

#[test]
fn only_the_diagram_module_uses_the_drawing_library() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let using: Vec<_> = files
        .iter()
        .filter(|f| std::fs::read_to_string(f).unwrap().contains("merman::"))
        .map(|f| f.strip_prefix(&src).unwrap().to_owned())
        .collect();
    assert_eq!(using, [PathBuf::from("diagram.rs")]);
}
