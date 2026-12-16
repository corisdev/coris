//! `Makefile`: its explicit targets, as written. Nothing is evaluated and
//! includes are not followed.

use super::TaskDef;

/// One task per explicit target: no pattern rules (`%`), no special targets
/// (a leading `.`), no targets built from variables, no assignments.
pub fn make_tasks(text: &str) -> Vec<TaskDef> {
    let mut tasks: Vec<TaskDef> = Vec::new();
    // The targets of the rule being read that have shown no recipe yet.
    let mut open: Vec<usize> = Vec::new();
    for (ix, line) in text.lines().enumerate() {
        if line.starts_with('\t') {
            let recipe = line.trim().trim_start_matches(['@', '-', '+']).trim();
            if !recipe.is_empty() {
                for task in open.drain(..) {
                    tasks[task].shown = recipe.to_string();
                }
            }
            continue;
        }
        let head = line.trim();
        if head.is_empty() || head.starts_with('#') {
            continue;
        }
        open.clear();
        let Some(colon) = head.find(':') else {
            continue;
        };
        let (targets, rest) = (&head[..colon], &head[colon + 1..]);
        // `A := b`, `A ::= b`, `A = b:c`.
        if rest.starts_with('=') || rest.starts_with(":=") || targets.contains('=') {
            continue;
        }
        // `target: VAR = value` sets a variable for the target.
        let sets_variable = rest
            .split(';')
            .next()
            .is_some_and(|deps| deps.contains('='));
        let inline = rest.split_once(';').map(|(_, recipe)| recipe.trim());
        for name in targets.split_whitespace() {
            if name.starts_with('.') || name.contains(['%', '$', '(']) {
                continue;
            }
            if tasks.iter().any(|t| t.name == name) || sets_variable {
                continue;
            }
            let mut task = TaskDef::new(name, format!("make {name}"));
            task.line = ix as u32 + 1;
            match inline.filter(|r| !r.is_empty()) {
                Some(recipe) => task.shown = recipe.to_string(),
                None => open.push(tasks.len()),
            }
            tasks.push(task);
        }
    }
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_targets_show_their_first_recipe_line() {
        let text = "\
CC := clang
CFLAGS ?= -O2
URL = http://example.com:80
include other.mk

.PHONY: build test
build: main.o
\t@$(CC) -o app main.o
\techo done

test lint:
\t-cargo test

%.o: %.c
\t$(CC) -c $<

$(OUT)/app: build
\tcp app $(OUT)

build: CFLAGS = -g
clean: ; rm -rf out
docs:
";
        let tasks = make_tasks(text);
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
                ("build", "$(CC) -o app main.o", "make build", 7),
                ("test", "cargo test", "make test", 11),
                ("lint", "cargo test", "make lint", 11),
                ("clean", "rm -rf out", "make clean", 21),
                ("docs", "make docs", "make docs", 22),
            ]
        );
    }

    #[test]
    fn a_file_of_variables_lists_nothing() {
        assert!(make_tasks("A := 1\nexport B ?= 2\n# c: d\n").is_empty());
    }
}
