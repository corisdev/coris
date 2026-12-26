//! Reads a public repository on GitHub with the user's own `gh` (`074`).
//! It changes nothing there:
//!
//! ```sh
//! CORIS_GH_REPO=<owner/name> CORIS_GH_BRANCHES=<a,b> \
//!   cargo test -p coris_git --test github_live -- --ignored --nocapture
//! ```

use coris_git::github::{Gh, Place};

#[test]
#[ignore = "needs the network and a login in gh"]
fn a_public_repository_is_read() {
    let repo = std::env::var("CORIS_GH_REPO").expect("CORIS_GH_REPO");
    let branches = std::env::var("CORIS_GH_BRANCHES").expect("CORIS_GH_BRANCHES");
    let env: Vec<_> = std::env::vars_os().collect();
    let path = std::env::var_os("PATH").expect("PATH");
    let gh = std::env::split_paths(&path)
        .map(|dir| dir.join("gh"))
        .find(|gh| gh.is_file())
        .expect("gh on PATH");
    let gh = Gh::new(gh, &env, std::env::temp_dir());
    let places: Vec<_> = branches
        .split(',')
        .map(|branch| Place {
            host: "github.com".into(),
            repo: repo.clone(),
            branch: branch.into(),
            tip: String::new(),
            pushed: None,
        })
        .collect();
    let found = gh.find("github.com", &places).expect("find");
    let found: Vec<_> = found.into_iter().flatten().collect();
    assert!(!found.is_empty(), "no pull request of these branches");
    for pr in gh.read("github.com", &found).expect("read") {
        let pr = pr.expect("a pull request");
        println!(
            "#{} {:?} {:?} {} into {}: {} checks, {:?}, {:?}",
            pr.number,
            pr.state,
            pr.mark(),
            pr.head.branch,
            pr.base,
            pr.checks.len(),
            pr.review,
            pr.merge
        );
        let threads = gh.threads(&pr).expect("threads");
        println!(
            "  {} open threads, {} comments",
            threads.open.len(),
            threads.general.len()
        );
        assert_eq!(threads.open.len(), pr.review.open_threads);
        if let Some(check) = pr.failed().find(|c| c.log.is_some()) {
            let log = gh.log(&pr, check).expect("log");
            println!(
                "  {}: {:?}, {} lines, last: {:?}",
                check.name,
                log.step,
                log.lines.len(),
                log.lines.last()
            );
        }
    }
}
