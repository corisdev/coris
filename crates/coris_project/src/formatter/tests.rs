use std::fs;

use super::*;

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn config(formatter: Formatter, path: &str) -> Config {
    Config {
        formatter,
        path: path.into(),
    }
}

fn prettier(dir: &str) -> Config {
    config(Formatter::Prettier, &format!("{dir}.prettierrc"))
}

fn biome(dir: &str) -> Config {
    config(Formatter::Biome, &format!("{dir}biome.json"))
}

fn paths(configs: &[Config]) -> Vec<(Formatter, String)> {
    let path = |c: &Config| c.path.to_string_lossy().replace('\\', "/");
    configs.iter().map(|c| (c.formatter, path(c))).collect()
}

#[test]
fn a_formatter_is_known_by_the_names_of_its_configuration() {
    let names = [
        (Formatter::Prettier, ".prettierrc"),
        (Formatter::Prettier, ".prettierrc.json"),
        (Formatter::Prettier, ".prettierrc.json5"),
        (Formatter::Prettier, ".prettierrc.yaml"),
        (Formatter::Prettier, ".prettierrc.yml"),
        (Formatter::Prettier, ".prettierrc.toml"),
        (Formatter::Prettier, ".prettierrc.mjs"),
        (Formatter::Prettier, "prettier.config.ts"),
        (Formatter::Biome, "biome.json"),
        (Formatter::Biome, "biome.jsonc"),
        (Formatter::Biome, ".biome.json"),
        (Formatter::Biome, ".biome.jsonc"),
        (Formatter::Oxfmt, ".oxfmtrc.json"),
        (Formatter::Oxfmt, ".oxfmtrc.jsonc"),
        (Formatter::Oxfmt, "oxfmt.config.ts"),
        (Formatter::Oxfmt, "oxfmt.config.mts"),
    ];
    for (formatter, name) in names {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), name, "{}");
        assert_eq!(paths(&find_all(dir.path())), [(formatter, name.into())]);
    }
    for name in [
        ".prettierrc.txt",
        ".prettierignore",
        ".editorconfig",
        "oxfmt.config.js",
    ] {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), name, "{}");
        assert!(find_all(dir.path()).is_empty(), "{name}");
    }
}

#[test]
fn package_files_name_prettier_by_their_key() {
    for (name, text, found) in [
        ("package.json", r#"{ "prettier": { "semi": false } }"#, true),
        ("package.json", r#"{ "prettier": "@acme/style" }"#, true),
        (
            "package.json",
            r#"{ "devDependencies": { "prettier": "3" } }"#,
            false,
        ),
        ("package.json", r#"{ "prettier": "#, false),
        ("package.yaml", "prettier:\n  semi: false\n", true),
        ("package.yaml", "name: web\n", false),
        ("package.yaml", "a: [", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), name, text);
        assert_eq!(!find_all(dir.path()).is_empty(), found, "{name} {text}");
    }
}

#[test]
fn the_nearest_place_comes_first_and_none_above_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let web = dir.path().join("web");
    put(dir.path(), ".prettierrc", "");
    put(&web, "biome.json", "{}");
    put(&web, ".prettierrc", "");
    put(&web, "admin/.oxfmtrc.json", "{}");
    put(&web, "admin/src/a.ts", "");
    let target = Target::new(&web, &web.join("admin/src/a.ts")).unwrap();
    let places = target.places();
    assert_eq!(places.len(), 2);
    assert_eq!(
        paths(&places[0]),
        [(Formatter::Oxfmt, "admin/.oxfmtrc.json".into())]
    );
    assert_eq!(
        paths(&places[1]),
        [
            (Formatter::Prettier, ".prettierrc".into()),
            (Formatter::Biome, "biome.json".into())
        ]
    );
}

#[test]
fn installed_and_ignored_folders_are_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), ".gitignore", "dist\n");
    put(dir.path(), "node_modules/x/.prettierrc", "");
    put(dir.path(), "dist/.prettierrc", "");
    put(dir.path(), "pkg/.prettierrc", "");
    assert_eq!(
        paths(&find_all(dir.path())),
        [(Formatter::Prettier, "pkg/.prettierrc".into())]
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_is_really_elsewhere_is_no_target() {
    let dir = tempfile::tempdir().unwrap();
    let web = dir.path().join("web");
    put(&web, "a.ts", "");
    put(dir.path(), "other/b.ts", "");
    std::os::unix::fs::symlink(dir.path().join("other"), web.join("link")).unwrap();
    assert!(Target::new(&web, &web.join("a.ts")).is_some());
    assert!(Target::new(&web, &web.join("link/b.ts")).is_none());
    assert!(Target::new(&web, &web.join("gone.ts")).is_none());
}

fn ran(decision: &Decision) -> Option<&Config> {
    decision.run.as_ref().map(Approved::config)
}

fn ask(answer: Option<&Answer>, places: &[Vec<Config>]) -> Decision {
    decide(true, answer, places, Path::new("a.ts"))
}

#[test]
fn nothing_runs_before_the_answer() {
    let one = [vec![prettier("")]];
    assert_eq!(
        ask(None, &one),
        Decision {
            run: None,
            ask: Some(Question::One(prettier("")))
        }
    );
    let two = [vec![prettier(""), biome("")]];
    assert_eq!(
        ask(None, &two).ask,
        Some(Question::Pick(vec![prettier(""), biome("")]))
    );
    assert_eq!(ask(None, &[]), Decision::default());
    // Not a file it is known for: only a run could tell.
    assert_eq!(
        decide(true, None, &one, Path::new("a.sql")),
        Decision::default()
    );
}

#[test]
fn nothing_runs_without_trust_or_after_a_no() {
    let all = [prettier("")];
    let yes = Answer::agree(None, &all[0], &all);
    let places = [all.to_vec()];
    assert_eq!(
        decide(false, Some(&yes), &places, Path::new("a.ts")),
        Decision::default()
    );
    assert_eq!(
        decide(false, None, &places, Path::new("a.ts")),
        Decision::default()
    );
    assert_eq!(ask(Some(&Answer::Off), &places), Decision::default());
    assert_eq!(ran(&ask(Some(&yes), &places)), Some(&all[0]));
}

#[test]
fn of_two_in_one_place_the_picked_one_runs_and_nothing_is_asked() {
    let all = [prettier(""), biome("")];
    let answer = Answer::agree(None, &all[1], &all);
    let decision = ask(Some(&answer), &[all.to_vec()]);
    assert_eq!((ran(&decision), &decision.ask), (Some(&all[1]), &None));
    assert_eq!(answer.in_use(&all), [Formatter::Biome]);
}

/// Biome was there all along: Prettier above it does not format its files.
#[test]
fn a_package_with_its_own_formatter_waits_for_its_own_yes() {
    let all = [prettier(""), biome("admin/")];
    let answer = Answer::agree(None, &all[0], &all);
    let admin = [vec![biome("admin/")], vec![prettier("")]];
    let decision = ask(Some(&answer), &admin);
    assert_eq!(decision.run, None);
    assert_eq!(decision.ask, Some(Question::New(biome("admin/"))));
    // "Keep As It Is": still nothing, and no question.
    let kept = answer.clone().keep(&all[1]);
    assert_eq!(ask(Some(&kept), &admin), Decision::default());
    // "Use Biome": each in its own package.
    let both = Answer::agree(Some(answer), &all[1], &all);
    assert_eq!(ran(&ask(Some(&both), &admin)), Some(&all[1]));
    assert_eq!(ran(&ask(Some(&both), &admin[1..])), Some(&all[0]));
    assert_eq!(both.in_use(&all), [Formatter::Prettier, Formatter::Biome]);
}

/// A new configuration, beside the old one or below it: the old one goes on.
#[test]
fn a_new_configuration_is_asked_about_and_the_old_one_goes_on() {
    let answer = Answer::agree(None, &prettier(""), &[prettier("")]);
    for (new, places) in [
        (biome(""), vec![vec![prettier(""), biome("")]]),
        (
            biome("admin/"),
            vec![vec![biome("admin/")], vec![prettier("")]],
        ),
    ] {
        let decision = ask(Some(&answer), &places);
        assert_eq!(ran(&decision), Some(&prettier("")));
        assert_eq!(decision.ask, Some(Question::New(new.clone())));
        let kept = answer.clone().keep(&new);
        let decision = ask(Some(&kept), &places);
        assert_eq!(
            (ran(&decision), &decision.ask),
            (Some(&prettier("")), &None)
        );
        let all = [prettier(""), new.clone()];
        let used = Answer::agree(Some(answer.clone()), &new, &all);
        let decision = ask(Some(&used), &places);
        assert_eq!((ran(&decision), &decision.ask), (Some(&new), &None));
    }
}

/// Answering one new configuration does not make the other an old one.
#[test]
fn a_second_new_configuration_stays_new() {
    let answer = Answer::agree(None, &prettier(""), &[prettier("")]);
    let oxfmt = config(Formatter::Oxfmt, "shop/.oxfmtrc.json");
    let all = [prettier(""), biome("admin/"), oxfmt.clone()];
    let answer = Answer::agree(Some(answer), &all[1], &all);
    let decision = ask(Some(&answer), &[vec![oxfmt.clone()], vec![prettier("")]]);
    assert_eq!(ran(&decision), Some(&prettier("")));
    assert_eq!(decision.ask, Some(Question::New(oxfmt)));
}

#[test]
fn two_agreed_formatters_that_meet_are_asked_about() {
    let all = [prettier(""), biome("admin/")];
    let answer = Answer::agree(None, &all[0], &all);
    let answer = Answer::agree(Some(answer), &all[1], &all);
    // Biome's configuration is new beside Prettier's.
    let decision = ask(Some(&answer), &[vec![prettier(""), biome("")]]);
    assert_eq!(ran(&decision), Some(&prettier("")));
    let both = vec![prettier(""), biome("")];
    assert_eq!(decision.ask, Some(Question::Pick(both)));
    // Both new: neither runs.
    let shop = vec![prettier("shop/"), biome("shop/")];
    let decision = ask(Some(&answer), &[shop.clone(), vec![prettier("")]]);
    assert_eq!(decision.run, None);
    assert_eq!(decision.ask, Some(Question::Pick(shop)));
}

#[test]
fn a_configuration_that_goes_and_comes_back_keeps_its_answer() {
    let all = [prettier("")];
    let answer = Answer::agree(None, &all[0], &all);
    assert_eq!(ask(Some(&answer), &[]), Decision::default());
    assert_eq!(ran(&ask(Some(&answer), &[all.to_vec()])), Some(&all[0]));
}

#[test]
fn settings_turn_a_formatter_on_and_off_everywhere() {
    let all = [prettier(""), biome(""), biome("admin/")];
    let on = Answer::set(Some(Answer::Off), Formatter::Prettier, true, &all);
    assert_eq!(on.in_use(&all), [Formatter::Prettier]);
    let both = Answer::set(Some(on), Formatter::Biome, true, &all);
    // Beside Prettier, Biome took its place.
    assert_eq!(both.in_use(&all), [Formatter::Biome]);
    let off = Answer::set(Some(both), Formatter::Biome, false, &all);
    assert_eq!(off, Answer::Off);
    // In different packages both can be on, and one goes alone.
    let all = [prettier(""), biome("admin/")];
    let one = Answer::set(None, Formatter::Prettier, true, &all);
    let both = Answer::set(Some(one), Formatter::Biome, true, &all);
    assert_eq!(both.in_use(&all).len(), 2);
    let one = Answer::set(Some(both), Formatter::Biome, false, &all);
    assert_eq!(one.in_use(&all), [Formatter::Prettier]);
    let admin = [vec![biome("admin/")], vec![prettier("")]];
    assert_eq!(ask(Some(&one), &admin), Decision::default());
}

#[test]
fn an_answer_is_read_as_it_was_saved() {
    let all = [prettier(""), biome("")];
    let answer = Answer::agree(None, &all[0], &all).keep(&biome("x/"));
    for answer in [Answer::Off, answer] {
        let json = answer.to_json().unwrap();
        assert_eq!(Answer::from_json(&json), Some(answer));
    }
    for bad in ["", "{}", "\"on\"", r#"{"on":{"agreed":["rustfmt"]}}"#] {
        assert_eq!(Answer::from_json(bad), None, "{bad}");
    }
}
