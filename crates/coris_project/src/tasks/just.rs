//! `justfile`: its public recipes, as written. Nothing is evaluated and
//! imports are not followed.

use super::TaskDef;

fn is_name(word: &str) -> bool {
    let mut chars = word.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One task per recipe that is neither `_private` nor marked `[private]`,
/// with the first line of its body as the command shown.
pub fn just_tasks(text: &str) -> Vec<TaskDef> {
    let mut tasks: Vec<TaskDef> = Vec::new();
    // The recipe whose body is being read, when it has shown nothing yet.
    let mut open: Option<usize> = None;
    let mut private = false;
    for (ix, line) in text.lines().enumerate() {
        if line.starts_with([' ', '\t']) {
            let body = line.trim().trim_start_matches(['@', '-']).trim();
            if let Some(task) = open.filter(|_| !body.is_empty()) {
                tasks[task].shown = body.to_string();
                open = None;
            }
            continue;
        }
        let head = line.trim();
        if head.is_empty() || head.starts_with('#') {
            continue;
        }
        open = None;
        if head.starts_with('[') {
            private = private || head.contains("private");
            continue;
        }
        let was_private = std::mem::take(&mut private);
        // `name := value`, `set shell := […]`, `alias b := build`.
        let Some(colon) = head.find(':').filter(|&c| !head[c + 1..].starts_with('=')) else {
            continue;
        };
        let Some(name) = head[..colon]
            .trim_start_matches('@')
            .split_whitespace()
            .next()
        else {
            continue;
        };
        if !is_name(name) || name.starts_with('_') || was_private {
            continue;
        }
        let mut task = TaskDef::new(name, format!("just {name}"));
        task.line = ix as u32 + 1;
        open = Some(tasks.len());
        tasks.push(task);
    }
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_recipes_show_their_first_line() {
        let text = "\
# Database
set shell := [\"bash\", \"-c\"]
db := \"postgres\"
alias m := migrate

migrate:
    sqlx migrate run
    echo done

# With parameters and a dependency.
@seed count=\"10\": migrate

    @cargo run --bin seed -- {{count}}

_helper:
    echo no

[private]
hidden:
    echo no

[group('ci')]
check:
    cargo check
empty:
";
        let tasks = just_tasks(text);
        let rows: Vec<_> = tasks
            .iter()
            .map(|t| {
                (
                    t.name.as_str(),
                    t.shown.as_str(),
                    t.command.as_str(),
                    t.line,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("migrate", "sqlx migrate run", "just migrate", 6),
                ("seed", "cargo run --bin seed -- {{count}}", "just seed", 11),
                ("check", "cargo check", "just check", 23),
                ("empty", "just empty", "just empty", 25),
            ]
        );
    }

    #[test]
    fn a_file_without_recipes_lists_nothing() {
        assert!(just_tasks("# nothing\nx := \"1\"\nimport 'other.just'\n").is_empty());
    }
}
