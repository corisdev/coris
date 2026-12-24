//! The rows of the PROBLEMS panel (`019` US3.2): the problems under their
//! files, or one after the other.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::diagnostics::{Diagnostic, Severity};

/// Which problems show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kinds {
    pub errors: bool,
    pub warnings: bool,
    /// Information and hints.
    pub infos: bool,
}

impl Kinds {
    pub const ALL: Kinds = Kinds {
        errors: true,
        warnings: true,
        infos: true,
    };

    pub fn shows(self, severity: Severity) -> bool {
        match severity {
            Severity::Error => self.errors,
            Severity::Warning => self.warnings,
            Severity::Information | Severity::Hint => self.infos,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    File {
        path: PathBuf,
        count: usize,
        collapsed: bool,
    },
    Problem {
        path: PathBuf,
        problem: Box<Diagnostic>,
    },
}

/// `problems` as they come (errors first) without files.
pub fn flat(problems: Vec<(PathBuf, Diagnostic)>) -> Vec<Row> {
    let row = |(path, problem)| Row::Problem {
        path,
        problem: Box::new(problem),
    };
    problems.into_iter().map(row).collect()
}

/// `problems` under their files, the files in the order of their first
/// problem: those with errors come first.
pub fn by_file(problems: Vec<(PathBuf, Diagnostic)>, collapsed: &BTreeSet<PathBuf>) -> Vec<Row> {
    let mut order: Vec<PathBuf> = Vec::new();
    let mut files: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
    for (path, problem) in problems {
        let of = files.entry(path).or_insert_with_key(|path| {
            order.push(path.clone());
            Vec::new()
        });
        of.push(problem);
    }
    let mut rows = Vec::new();
    for path in order {
        let problems = files.remove(&path).unwrap_or_default();
        let collapsed = collapsed.contains(&path);
        rows.push(Row::File {
            path: path.clone(),
            count: problems.len(),
            collapsed,
        });
        if !collapsed {
            rows.extend(problems.into_iter().map(|problem| Row::Problem {
                path: path.clone(),
                problem: Box::new(problem),
            }));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Raw;

    fn problem(path: &str, severity: Severity, line: u32) -> (PathBuf, Diagnostic) {
        let problem = Diagnostic {
            range: 0..0,
            line,
            column: 1,
            severity,
            message: String::new(),
            source: None,
            code: None,
            server: None,
            raw: Raw::default(),
        };
        (path.into(), problem)
    }

    /// A file as "path count" ("+" when collapsed), a problem as its line.
    fn told(rows: &[Row]) -> Vec<String> {
        let tell = |row: &Row| match row {
            Row::File {
                path,
                count,
                collapsed,
            } => format!(
                "{} {count}{}",
                path.display(),
                if *collapsed { "+" } else { "" }
            ),
            Row::Problem { problem, .. } => problem.line.to_string(),
        };
        rows.iter().map(tell).collect()
    }

    #[test]
    fn problems_go_under_their_files_and_a_collapsed_file_hides_them() {
        // As the store sorts them.
        let problems = vec![
            problem("b", Severity::Error, 7),
            problem("c", Severity::Error, 1),
            problem("a", Severity::Warning, 2),
            problem("b", Severity::Warning, 3),
        ];
        let mut collapsed = BTreeSet::new();
        let rows = by_file(problems.clone(), &collapsed);
        assert_eq!(told(&rows), ["b 2", "7", "3", "c 1", "1", "a 1", "2"]);
        collapsed.insert(PathBuf::from("b"));
        let rows = by_file(problems.clone(), &collapsed);
        assert_eq!(told(&rows), ["b 2+", "c 1", "1", "a 1", "2"]);
        assert_eq!(told(&flat(problems)), ["7", "1", "2", "3"]);
    }

    #[test]
    fn hints_go_with_information() {
        let only = Kinds {
            errors: false,
            warnings: false,
            infos: true,
        };
        let all = [
            Severity::Error,
            Severity::Warning,
            Severity::Information,
            Severity::Hint,
        ];
        assert_eq!(all.map(|s| only.shows(s)), [false, false, true, true]);
        assert_eq!(all.map(|s| Kinds::ALL.shows(s)), [true; 4]);
    }
}
