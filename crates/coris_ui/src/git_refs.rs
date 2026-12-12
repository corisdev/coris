//! The ref panel below the changes: branches, remotes, stashes or tags of
//! every repository, one tab at a time (`Main.dc.html`, Changes tab).

use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{RefEntry, RefKind};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    div,
};

use crate::git_panel::GitPanel;
use crate::icons::{Codicon, codicon};
use crate::sidebar;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, dot};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

/// The tab's title, its tooltip, its icon and the empty line.
fn tab(kind: RefKind) -> (&'static str, &'static str, Codicon, &'static str) {
    match kind {
        RefKind::Branch => ("Branches", "Branches", Codicon::GitBranch, "No branches"),
        RefKind::Remote => ("Remotes", "Remotes", Codicon::Cloud, "No remotes"),
        RefKind::Stash => ("Stashes", "Stashes", Codicon::Archive, "No stashes"),
        RefKind::Tag => ("Tags", "Tags", Codicon::Tag, "No tags"),
    }
}

/// The Repositories section: its header, then the tabs and the list while
/// it is open.
pub fn render(panel: &GitPanel, cx: &mut Context<GitPanel>) -> impl IntoElement {
    let open = panel.refs_open;
    let section = div()
        .id("git-refs")
        .when(open, |this| this.h(size(theme::REF_PANEL_HEIGHT)))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_t_1()
        .border_color(color(theme::BORDER))
        .child(
            sidebar::section_header("git-section-refs", "Repositories", open)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.refs_open = !this.refs_open;
                    cx.notify();
                }))
                .test_support(),
        );
    if !open {
        return section.test_support();
    }
    let (title, _, _, empty) = tab(panel.ref_kind);
    let mut header = div()
        .h(size(theme::REF_TAB_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_6))
        .border_b_1()
        .border_color(color(theme::BORDER));
    for kind in RefKind::ALL {
        let (_, label, glyph, _) = tab(kind);
        let active = kind == panel.ref_kind;
        let token = if active {
            theme::FOREGROUND_BRIGHT
        } else {
            theme::MUTED
        };
        header = header.child(
            div()
                .id(ElementId::Name(format!("ref-tab-{kind:?}").into()))
                .relative()
                .size(size(theme::REF_TAB_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .role(Role::Tab)
                .aria_label(label)
                .aria_selected(active)
                .child(codicon(glyph, theme::TREE_ICON_SIZE, token))
                .when(active, |this| {
                    this.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(size(theme::INDICATOR_THICKNESS))
                            .bg(color(theme::PRIMARY)),
                    )
                })
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_ref_kind(kind, window, cx)
                }))
                .test_support(),
        );
    }
    let header = header
        .child(
            div()
                .id("refs-title")
                .ml(size(theme::SPACE_8))
                .text_size(size(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::MUTED))
                .role(Role::Heading)
                .aria_label(title.to_uppercase())
                .child(title.to_uppercase())
                .test_support(),
        )
        .child(div().flex_1())
        .child(
            sidebar::action("refs-refresh", "Refresh", Codicon::Refresh)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.reload_refs(window, cx)),
                )
                .test_support(),
        );

    let now = now();
    let mut list = div()
        .id("refs-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col();
    for block in &panel.repos {
        let id = block.id;
        let open = panel.ref_expanded.contains(&id);
        list = list.child(
            row()
                .id(ElementId::Name(format!("ref-repo-{}", block.name).into()))
                .px(size(theme::SPACE_8))
                .cursor_pointer()
                .aria_expanded(open)
                .child(sidebar::twisty(Some(open)))
                .child(codicon(Codicon::Repo, theme::ICON_SIZE_SMALL, theme::MUTED))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(block.name.clone()),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(block.refs.len().to_string()),
                )
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_ref_repo(id, cx)),
                )
                .test_support(),
        );
        if !open {
            continue;
        }
        if block.refs.is_empty() {
            list = list.child(
                row()
                    .id(ElementId::Name(format!("ref-empty-{}", block.name).into()))
                    .role(Role::ListItem)
                    .aria_label(empty)
                    .pl(size(theme::REF_EMPTY_INSET))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::SUBTLE))
                    .child(empty)
                    .test_support(),
            );
        }
        for entry in &block.refs {
            let agent = panel.agent_branches.contains(&(id, entry.name.clone()));
            list = list.child(item(&block.name, entry, agent, now, cx));
        }
    }

    section.child(header).child(list).test_support()
}

fn row() -> gpui_kit::Div {
    div()
        .h(size(theme::ROW_HEIGHT_COMPACT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pr(size(theme::SPACE_8))
        .whitespace_nowrap()
}

fn item(
    repo: &str,
    entry: &RefEntry,
    agent: bool,
    now: i64,
    cx: &mut Context<GitPanel>,
) -> impl IntoElement {
    let detail = detail_line(entry, now);
    let name_token = if entry.current {
        theme::FOREGROUND_BRIGHT
    } else {
        theme::FOREGROUND
    };
    row()
        .id(ElementId::Name(
            format!("ref-item-{repo}-{}", entry.name).into(),
        ))
        .role(Role::ListItem)
        .aria_label(entry.name.clone())
        .aria_description(detail.clone())
        .aria_selected(entry.current)
        .pl(size(theme::REF_ITEM_INSET))
        .when(entry.current, |this| this.bg(color(theme::SELECTED)))
        .child(
            div()
                .w(size(theme::REF_CHECK_WIDTH))
                .flex_shrink_0()
                .text_color(color(theme::SUCCESS))
                .child(if entry.current { "✓" } else { "" }),
        )
        .child(if agent {
            dot(theme::AGENT, theme::DOT_SIZE)
        } else {
            div().flex_shrink_0().size(size(theme::DOT_SIZE))
        })
        .child(
            div()
                .font_family(Fonts::mono(cx))
                .text_size(size(theme::TEXT_SM))
                .text_color(color(name_token))
                .child(entry.name.clone()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(detail),
        )
        .test_support()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// The line after a ref's name (data-model.md, `RefEntry.detail`).
pub fn detail_line(entry: &RefEntry, now: i64) -> String {
    let d = &entry.detail;
    let age = d.time.map(|t| age(now - t));
    let with_age = |text: String| match &age {
        Some(age) => format!("{text} · {age}"),
        None => text,
    };
    match entry.kind {
        RefKind::Branch => {
            if d.merged {
                "merged".to_owned()
            } else if d.ahead > 0 {
                with_age(format!("↑{}", d.ahead))
            } else if let Some(upstream) = &d.upstream {
                with_age(upstream.clone())
            } else {
                age.unwrap_or_default()
            }
        }
        RefKind::Remote => d.url.as_deref().map(remote_line).unwrap_or_default(),
        RefKind::Stash => match &d.message {
            Some(message) => with_age(message.clone()),
            None => age.unwrap_or_default(),
        },
        RefKind::Tag => age.unwrap_or_default(),
    }
}

/// `github.com/acme/shop-api` → "GitHub · acme/shop-api".
fn remote_line(url: &str) -> String {
    let (host, path) = url.split_once('/').unwrap_or((url, ""));
    let host = match host {
        "github.com" => "GitHub",
        "gitlab.com" => "GitLab",
        "bitbucket.org" => "Bitbucket",
        other => other,
    };
    if path.is_empty() {
        host.to_owned()
    } else {
        format!("{host} · {path}")
    }
}

/// "2 min ago", "1 hour ago", "3 weeks ago".
pub fn age(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds < MINUTE {
        return "just now".to_owned();
    }
    if seconds < HOUR {
        return format!("{} min ago", seconds / MINUTE);
    }
    let (n, unit) = if seconds < DAY {
        (seconds / HOUR, "hour")
    } else if seconds < WEEK {
        (seconds / DAY, "day")
    } else if seconds < MONTH {
        (seconds / WEEK, "week")
    } else if seconds < YEAR {
        (seconds / MONTH, "month")
    } else {
        (seconds / YEAR, "year")
    };
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{plural} ago")
}

#[cfg(test)]
mod tests {
    use coris_git::RefDetail;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::git_panel::tests::{click, label, open_sample, present, with};

    fn description(
        cx: &mut TestAppContext,
        window: gpui_kit::WindowHandle<gpui_kit::base::Root>,
        id: &str,
    ) -> Option<String> {
        let id = id.to_owned();
        with(cx, window, |w, _| {
            w.find(id).description().map(str::to_owned)
        })
    }

    #[gpui_kit::test]
    fn tabs_switch_the_ref_list(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert_eq!(label(cx, window, "refs-title"), "BRANCHES");
        let current = with(cx, window, |w, _| w.find("ref-item-api-agent/refund"));
        assert_eq!(current.selected(), Some(true));
        assert_eq!(current.description(), Some("↑1 · 2 min ago"));
        assert_eq!(
            description(cx, window, "ref-item-api-agent/axum-upgrade").as_deref(),
            Some("merged")
        );

        click(cx, window, "ref-tab-Remote");
        assert_eq!(label(cx, window, "refs-title"), "REMOTES");
        assert_eq!(
            description(cx, window, "ref-item-api-origin").as_deref(),
            Some("GitHub · acme/shop-api")
        );
        assert!(!present(cx, window, "ref-item-api-agent/refund"));

        click(cx, window, "ref-tab-Stash");
        assert_eq!(label(cx, window, "refs-title"), "STASHES");
        assert!(present(cx, window, "ref-item-api-stash@{0}"));
        assert_eq!(label(cx, window, "ref-empty-web"), "No stashes");

        click(cx, window, "ref-tab-Tag");
        assert_eq!(label(cx, window, "refs-title"), "TAGS");
        assert!(present(cx, window, "ref-item-api-v1.4.0"));

        click(cx, window, "refs-refresh");
        assert!(present(cx, window, "ref-item-api-v1.4.0"));
    }

    #[gpui_kit::test]
    fn repository_rows_collapse_their_refs(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert!(present(cx, window, "ref-item-api-main"));
        click(cx, window, "ref-repo-api");
        assert!(!present(cx, window, "ref-item-api-main"));
        assert!(present(cx, window, "ref-item-web-main"));
        click(cx, window, "ref-repo-api");
        assert!(present(cx, window, "ref-item-api-main"));
    }

    fn entry(kind: RefKind, detail: RefDetail) -> RefEntry {
        RefEntry {
            kind,
            name: "x".into(),
            current: false,
            detail,
        }
    }

    #[test]
    fn ages_read_as_the_design() {
        assert_eq!(age(2 * MINUTE), "2 min ago");
        assert_eq!(age(HOUR), "1 hour ago");
        assert_eq!(age(3 * HOUR), "3 hours ago");
        assert_eq!(age(2 * DAY), "2 days ago");
        assert_eq!(age(WEEK), "1 week ago");
        assert_eq!(age(21 * DAY), "3 weeks ago");
        assert_eq!(age(10), "just now");
    }

    #[test]
    fn branch_lines_take_the_first_rule_that_applies() {
        let now = 10 * DAY;
        let at = Some(now - 2 * MINUTE);
        let merged = RefDetail {
            merged: true,
            ahead: 3,
            time: at,
            ..Default::default()
        };
        assert_eq!(detail_line(&entry(RefKind::Branch, merged), now), "merged");
        let ahead = RefDetail {
            ahead: 1,
            upstream: Some("origin/x".into()),
            time: at,
            ..Default::default()
        };
        assert_eq!(
            detail_line(&entry(RefKind::Branch, ahead), now),
            "↑1 · 2 min ago"
        );
        let tracking = RefDetail {
            upstream: Some("origin/main".into()),
            time: at,
            ..Default::default()
        };
        assert_eq!(
            detail_line(&entry(RefKind::Branch, tracking), now),
            "origin/main · 2 min ago"
        );
        let local = RefDetail {
            time: at,
            ..Default::default()
        };
        assert_eq!(
            detail_line(&entry(RefKind::Branch, local), now),
            "2 min ago"
        );
    }

    #[test]
    fn remotes_name_known_hosts() {
        let github = RefDetail {
            url: Some("github.com/acme/shop-api".into()),
            ..Default::default()
        };
        assert_eq!(
            detail_line(&entry(RefKind::Remote, github), 0),
            "GitHub · acme/shop-api"
        );
        assert_eq!(remote_line("git.example.com/a/b"), "git.example.com · a/b");
    }

    #[test]
    fn stashes_show_their_message() {
        let now = DAY;
        let stash = RefDetail {
            message: Some("WIP on agent/refund".into()),
            time: Some(now - 3 * HOUR),
            ..Default::default()
        };
        assert_eq!(
            detail_line(&entry(RefKind::Stash, stash), now),
            "WIP on agent/refund · 3 hours ago"
        );
    }
}
