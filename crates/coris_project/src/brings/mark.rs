//! Marks (research R6): a SHA-256 of whatever of an entry counts, with the
//! scripts its command names. A hash of the standard library would not do, as
//! a repository could be made to collide with it.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest as _, Sha256};

use super::{MAX_FILE, Reader, Source, stamp};

/// Parts hashed one after the other, each with its length, so that no two
/// lists of parts give the same bytes.
#[derive(Debug, Clone, Default)]
pub(super) struct Hash(Sha256);

impl Hash {
    pub fn of(bytes: &[u8]) -> String {
        let mut hash = Self::default();
        hash.bytes(bytes);
        hash.end()
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    pub fn add(&mut self, part: &str) {
        self.bytes(part.as_bytes());
    }

    /// A value whatever the order of its keys.
    pub fn value(&mut self, value: &Value) {
        match value {
            Value::Object(map) => {
                self.add("{");
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                for key in keys {
                    self.add(key);
                    self.value(&map[key]);
                }
                self.add("}");
            }
            Value::Array(items) => {
                self.add("[");
                items.iter().for_each(|item| self.value(item));
                self.add("]");
            }
            // As JSON, so that "1" is not 1.
            other => self.add(&other.to_string()),
        }
    }

    pub fn end(self) -> String {
        let digest = self.0.finalize();
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The longest word that can be a path.
const MAX_WORD: usize = 1_024;
/// Paths looked up in one reading. What a file made to be slow names beyond
/// that counts as not read.
const MAX_LOOKUPS: usize = 20_000;

impl Reader {
    /// The files of the checkout that `value` names in any of its texts, with
    /// their hashes (FR-009).
    pub(super) fn scripts_of(&mut self, source: &Source, value: &Value) -> Vec<(String, String)> {
        let mut texts = Vec::new();
        strings(value, &mut texts);
        let checkout = self.checkout.clone();
        let here = source.path.parent().unwrap_or(&checkout.dir);
        let mut words: Vec<String> = Vec::new();
        for text in texts {
            let text = text
                .replace("$(git rev-parse --show-toplevel)", &text_of(&checkout.root))
                .replace("`git rev-parse --show-toplevel`", &text_of(&checkout.root))
                .replace("${CLAUDE_PROJECT_DIR}", &text_of(&checkout.dir))
                .replace("$CLAUDE_PROJECT_DIR", &text_of(&checkout.dir))
                .replace("${CLAUDE_SKILL_DIR}", &text_of(here));
            let end = |c: char| c.is_whitespace() || ";|&<>()=,`{}".contains(c);
            // `"$DIR"/run.js` is one word of a shell, `"my dir/run.js"` too.
            let bare = text.replace(['"', '\''], "");
            words.extend(bare.split(end).map(str::to_owned));
            for part in text.split(['"', '\'']) {
                words.push(part.trim().to_owned());
                words.extend(part.split(end).map(str::to_owned));
            }
        }
        words.retain(|w| !w.is_empty() && w.len() <= MAX_WORD);
        words.sort();
        words.dedup();
        self.lookups += words.len();
        // `cd tools && node run.js`: a folder it names counts as a start too.
        let mut starts = vec![checkout.dir.clone(), checkout.root.clone()];
        let folders = words.iter().map(|w| checkout.dir.join(w));
        let folders = folders.filter(|d| d.is_dir() && d.starts_with(&checkout.root));
        starts.extend(folders.collect::<Vec<_>>());
        starts.dedup();
        let mut found = Vec::new();
        self.lookups += words.len() * starts.len();
        if self.lookups > MAX_LOOKUPS {
            if let Ok(meta) = std::fs::metadata(&source.path) {
                self.beyond(&source.path, &meta);
            }
            return found;
        }
        for word in &words {
            let paths = starts.iter().map(|start| start.join(word));
            for path in paths.collect::<Vec<_>>() {
                found.extend(self.script(&path));
            }
        }
        found.sort();
        found.dedup();
        found
    }

    fn script(&mut self, path: &Path) -> Option<(String, String)> {
        let real = std::fs::canonicalize(path).ok()?;
        let meta = std::fs::metadata(&real).ok().filter(|m| m.is_file())?;
        if !self.inside(&real) {
            // A link of the checkout that leads out of it.
            let own = self.inside(path) && !path.components().any(|c| c.as_os_str() == "..");
            return own.then(|| (self.place(path), stamp(&real, &meta)));
        }
        let place = self.place(&real);
        if let Some(hash) = self.scripts.get(&real) {
            return Some((place, hash.clone()));
        }
        let hash = match meta.len() <= MAX_FILE && self.take(&real, &meta) {
            true => std::fs::read(&real).map_or_else(|e| e.to_string(), |b| Hash::of(&b)),
            false => stamp(Path::new(""), &meta),
        };
        self.scripts.insert(real, hash.clone());
        Some((place, hash))
    }
}

fn text_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Every text in a value, keys left out.
fn strings<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => found.push(text),
        Value::Array(items) => items.iter().for_each(|v| strings(v, found)),
        Value::Object(map) => map.values().for_each(|v| strings(v, found)),
        _ => {}
    }
}

impl Reader {
    /// The hash of every file of a folder that counts as a whole.
    pub(super) fn folder_mark(&mut self, files: &[PathBuf]) -> Value {
        let mut hash = Hash::default();
        for file in files {
            if let Some((place, script)) = self.script(file) {
                hash.add(&place);
                hash.add(&script);
            }
        }
        Value::String(hash.end())
    }
}
