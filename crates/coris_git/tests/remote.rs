//! User details and remotes (`026`) against real repositories: reads through
//! `git2`, writes through the `git` program.
#![cfg(unix)]

mod common;

use common::Fixture;
use coris_git::{IdentityField, RemoteEdit, RemoteInfo, Repository};

fn edit(name: &str, fetch: &str, push: Option<&str>) -> RemoteEdit {
    RemoteEdit {
        name: name.into(),
        fetch_url: fetch.into(),
        push_url: push.map(str::to_owned),
    }
}

fn remote(f: &Fixture, name: &str) -> Option<RemoteInfo> {
    f.repo
        .remotes()
        .unwrap()
        .into_iter()
        .find(|r| r.name == name)
}

#[test]
fn set_identity_writes_the_repository_config_and_unset_is_idempotent() {
    let f = Fixture::new();
    // The fixture sets both in the repository.
    let identity = f.repo.identity().unwrap();
    assert_eq!(identity.email.value.as_deref(), Some("test@example.com"));
    assert!(identity.email.local);

    f.repo
        .set_identity(IdentityField::Email, Some("you@work.example"))
        .unwrap();
    assert_eq!(
        f.git(&["config", "--local", "user.email"]),
        "you@work.example"
    );
    assert_eq!(
        f.repo.identity().unwrap().email.value.as_deref(),
        Some("you@work.example")
    );

    f.repo.set_identity(IdentityField::Email, None).unwrap();
    assert!(
        f.try_git_in(&f.work, &["config", "--local", "user.email"])
            .is_err()
    );
    assert!(!f.repo.identity().unwrap().email.local);
    f.repo.set_identity(IdentityField::Email, None).unwrap();
}

#[test]
fn remotes_list_urls_and_the_default() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("a");
    assert!(f.repo.remotes().unwrap().is_empty());
    f.with_origin();
    f.git(&["remote", "add", "upstream", "https://example.com/up.git"]);
    f.git(&["config", "remote.upstream.pushurl", "no_push"]);
    let origin = remote(&f, "origin").unwrap();
    assert!(origin.default);
    assert_eq!(origin.push_url, None);
    let upstream = remote(&f, "upstream").unwrap();
    assert!(!upstream.default);
    assert_eq!(upstream.fetch_url, "https://example.com/up.git");
    assert_eq!(upstream.push_url.as_deref(), Some("no_push"));

    // The tracked remote wins over `origin`.
    f.git(&["config", "branch.main.remote", "upstream"]);
    assert!(remote(&f, "upstream").unwrap().default);
    assert!(!remote(&f, "origin").unwrap().default);
}

#[test]
fn add_edit_and_remove_a_remote() {
    let f = Fixture::new();
    f.repo
        .add_remote(&edit(
            "deploy",
            "https://example.com/a.git",
            Some("https://example.com/b.git"),
        ))
        .unwrap();
    let added = remote(&f, "deploy").unwrap();
    assert_eq!(added.fetch_url, "https://example.com/a.git");
    assert_eq!(added.push_url.as_deref(), Some("https://example.com/b.git"));

    f.repo
        .edit_remote(
            "deploy",
            &edit(
                "release",
                "https://example.com/c.git",
                Some("https://example.com/d.git"),
            ),
        )
        .unwrap();
    assert!(remote(&f, "deploy").is_none());
    let edited = remote(&f, "release").unwrap();
    assert_eq!(edited.fetch_url, "https://example.com/c.git");
    assert_eq!(
        edited.push_url.as_deref(),
        Some("https://example.com/d.git")
    );

    f.repo
        .edit_remote(
            "release",
            &edit("release", "https://example.com/c.git", None),
        )
        .unwrap();
    assert_eq!(remote(&f, "release").unwrap().push_url, None);

    // Git refuses a second remote of the same name; nothing changes.
    assert!(
        f.repo
            .add_remote(&edit("release", "https://example.com/e.git", None))
            .is_err()
    );
    assert_eq!(f.repo.remotes().unwrap().len(), 1);

    f.repo.remove_remote("release").unwrap();
    assert!(f.repo.remotes().unwrap().is_empty());
}

#[test]
fn fetch_and_prune_one_remote() {
    let f = Fixture::new();
    f.write("a.txt", "a\n");
    f.commit_all("a");
    let origin = f.with_origin();
    let other = f.other_clone(&origin);
    f.git_in(&other, &["push", "-q", "origin", "main:gone"]);
    f.repo.fetch_remote("origin").unwrap();
    assert!(f.try_git_in(&f.work, &["rev-parse", "origin/gone"]).is_ok());

    f.git_in(&other, &["push", "-q", "origin", "--delete", "gone"]);
    f.repo.prune_remote("origin").unwrap();
    assert!(
        f.try_git_in(&f.work, &["rev-parse", "origin/gone"])
            .is_err()
    );

    assert!(f.repo.fetch_remote("--upload-pack=x").is_err());
}
