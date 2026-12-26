//! What Coris asks GitHub, and its answers in Coris's own terms (research
//! R4, R8, R9). A word GitHub adds later never fails a read: data-model.md
//! says what it counts as.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::gh::now;
use super::{
    AutoMerge, Check, CheckState, Decision, Gh, Head, Impossible, Job, Merging, Method, Place,
    PrState, PullRequest, Review, Trouble, TurnedOff, Wait,
};

/// Branches looked up in one request.
const FIND: usize = 10;
/// Pull requests read in one request: more take too long (research R4).
const READ: usize = 5;
/// Pages of 100 checks that are read.
const CHECK_PAGES: usize = 10;

/// The pull request of a branch, not read yet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    pub id: String,
    pub number: u64,
}

/// What people wrote on a pull request, read when the user asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Threads {
    /// Open ones on lines, in the order of the files.
    pub open: Vec<Thread>,
    /// On the pull request as a whole.
    pub general: Vec<Thread>,
    /// GitHub has more than were read.
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    /// The file, and the line there if it still has one.
    pub place: Option<(String, Option<u32>)>,
    /// The text of that line when the comment was written.
    pub line_text: Option<String>,
    pub author: String,
    pub bot: bool,
    pub text: String,
    pub url: Option<String>,
    pub replies: Vec<Reply>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub author: String,
    pub text: String,
}

const FOUND: &str = "nodes{id number state createdAt headRepository{nameWithOwner}}";

/// The checks of one page; `$ID` is the pull request's.
const CHECKS: &str = "pageInfo{hasNextPage endCursor} nodes{__typename \
    ... on CheckRun{databaseId name status conclusion startedAt completedAt detailsUrl title isRequired(pullRequestId:$ID) \
    checkSuite{app{slug} workflowRun{event workflow{name}}}} \
    ... on StatusContext{context state description targetUrl createdAt isRequired(pullRequestId:$ID)}}";

const PULL_REQUEST: &str = "id number title url isDraft state createdAt mergedAt closedAt mergedBy{login} \
    mergeStateStatus headRefName headRefOid headRepository{nameWithOwner} baseRefName \
    additions deletions changedFiles reviewDecision \
    viewerCanEnableAutoMerge isMergeQueueEnabled isInMergeQueue \
    autoMergeRequest{mergeMethod enabledBy{login}} \
    latestOpinionatedReviews(first:50){nodes{state submittedAt authorCanPushToRepository author{login}}} \
    reviewThreads(first:100){nodes{isResolved}} \
    baseRef{refUpdateRule{requiredApprovingReviewCount requiredStatusCheckContexts requiresConversationResolution requiresLinearHistory} \
    rules(first:50){nodes{type parameters{__typename \
    ... on RequiredStatusChecksParameters{requiredStatusChecks{context}} \
    ... on PullRequestParameters{requiredApprovingReviewCount requiredReviewThreadResolution allowedMergeMethods}}}}} \
    timelineItems(last:1,itemTypes:[AUTO_MERGE_DISABLED_EVENT]){nodes{... on AutoMergeDisabledEvent{createdAt reason reasonCode disabler{login}}}} \
    repository{nameWithOwner autoMergeAllowed squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed viewerDefaultMergeMethod viewerPermission}";

impl Gh {
    /// The pull request of each place of `host`, in their order: the newest
    /// open one, else the newest (US1.7). A repository the login cannot see
    /// has none.
    pub fn find(&self, host: &str, places: &[Place]) -> Result<Vec<Option<Found>>, Trouble> {
        let mut found = Vec::new();
        for places in places.chunks(FIND) {
            let (mut args, mut fields) = (Vec::new(), String::new());
            let mut variables = Map::new();
            for (i, place) in places.iter().enumerate() {
                let (owner, name) = place.repo.split_once('/').unwrap_or(("", &place.repo));
                args.push(format!("$o{i}:String!,$n{i}:String!,$b{i}:String!"));
                let list = format!(
                    "pullRequests(headRefName:$b{i},first:20,orderBy:{{field:CREATED_AT,direction:DESC}}){{{FOUND}}}"
                );
                // A fork's pull requests are listed where they go to.
                fields.push_str(&format!(
                    " r{i}:repository(owner:$o{i},name:$n{i}){{nameWithOwner {list} parent{{{list}}}}}"
                ));
                variables.insert(format!("o{i}"), json!(owner));
                variables.insert(format!("n{i}"), json!(name));
                variables.insert(format!("b{i}"), json!(place.branch));
            }
            let query = format!("query Find({}){{{fields}}}", args.join(","));
            let data = self.graphql(host, &query, Value::Object(variables))?;
            found.extend((0..places.len()).map(|i| newest(&data[format!("r{i}")])));
        }
        Ok(found)
    }

    /// Reads pull requests of `host`, in their order; `None` for one that is
    /// gone.
    pub fn read(&self, host: &str, found: &[Found]) -> Result<Vec<Option<PullRequest>>, Trouble> {
        let mut read = Vec::new();
        for found in found.chunks(READ) {
            let (mut args, mut fields) = (Vec::new(), String::new());
            let mut variables = Map::new();
            for (i, pr) in found.iter().enumerate() {
                args.push(format!("$i{i}:ID!"));
                let checks = CHECKS.replace("$ID", &format!("$i{i}"));
                fields.push_str(&format!(
                    " p{i}:node(id:$i{i}){{... on PullRequest{{{PULL_REQUEST} statusCheckRollup{{contexts(first:100){{{checks}}}}}}}}}"
                ));
                variables.insert(format!("i{i}"), json!(pr.id));
            }
            let query = format!("query Read({}){{viewer{{login}}{fields}}}", args.join(","));
            let data = self.graphql(host, &query, Value::Object(variables))?;
            let you = data["viewer"]["login"].as_str().unwrap_or_default();
            for i in 0..found.len() {
                let node = &data[format!("p{i}")];
                let more = self.more_checks(host, node)?;
                read.push(pull_request(host, you, node, &more, now()));
            }
        }
        Ok(read)
    }

    /// The checks after the first hundred.
    fn more_checks(&self, host: &str, node: &Value) -> Result<Vec<Value>, Trouble> {
        let mut more = Vec::new();
        let mut page = node["statusCheckRollup"]["contexts"]["pageInfo"].clone();
        for _ in 1..CHECK_PAGES {
            if page["hasNextPage"] != true {
                break;
            }
            let checks = CHECKS.replace("$ID", "$id");
            let query = format!(
                "query Checks($id:ID!,$after:String!){{node(id:$id){{... on PullRequest{{statusCheckRollup{{contexts(first:100,after:$after){{{checks}}}}}}}}}}}"
            );
            let variables = json!({ "id": node["id"], "after": page["endCursor"] });
            let data = self.graphql(host, &query, variables)?;
            let contexts = &data["node"]["statusCheckRollup"]["contexts"];
            more.extend(list(&contexts["nodes"]).cloned());
            page = contexts["pageInfo"].clone();
        }
        Ok(more)
    }

    /// What people wrote on `of`: open threads with their replies, and the
    /// comments on the whole.
    pub fn threads(&self, of: &PullRequest) -> Result<Threads, Trouble> {
        let query = "query Threads($id:ID!){node(id:$id){... on PullRequest{\
            reviewThreads(first:100){pageInfo{hasNextPage} nodes{id isResolved isOutdated path line originalLine \
            comments(first:50){nodes{author{login __typename} body url diffHunk}}}} \
            reviews(last:100){nodes{id author{login __typename} body url}} \
            comments(last:100){pageInfo{hasPreviousPage} nodes{id author{login __typename} body url isMinimized}}}}}";
        let data = self.graphql(&of.host, query, json!({ "id": of.id }))?;
        Ok(threads(&data["node"]))
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Of the pull requests from the repository's own branch, the newest open
/// one, else the newest. Other people have branches of the same name.
fn newest(repo: &Value) -> Option<Found> {
    let own = repo["nameWithOwner"].as_str()?;
    let all = list(&repo["pullRequests"]["nodes"])
        .chain(list(&repo["parent"]["pullRequests"]["nodes"]))
        .filter(|pr| {
            pr["headRepository"]["nameWithOwner"]
                .as_str()
                .is_some_and(|head| head.eq_ignore_ascii_case(own))
        });
    let pr = all.max_by_key(|pr| {
        (
            pr["state"] == "OPEN",
            pr["createdAt"].as_str().unwrap_or_default().to_owned(),
        )
    })?;
    Some(Found {
        id: text(&pr["id"])?,
        number: pr["number"].as_u64()?,
    })
}

fn pull_request(
    host: &str,
    you: &str,
    node: &Value,
    more: &[Value],
    read_at: u64,
) -> Option<PullRequest> {
    let state = match node["state"].as_str()? {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ if node["isDraft"] == true => PrState::Draft,
        _ => PrState::Open,
    };
    let base = text(&node["baseRefName"])?;
    let rules = Rules::of(&node["baseRef"]);
    let nodes = list(&node["statusCheckRollup"]["contexts"]["nodes"]);
    let checks = checks(nodes.chain(more), &rules);
    let review = review(node);
    let repo = text(&node["repository"]["nameWithOwner"])?;
    let head = Head {
        repo: text(&node["headRepository"]["nameWithOwner"]).unwrap_or_else(|| repo.clone()),
        branch: text(&node["headRefName"])?,
        commit: text(&node["headRefOid"])?,
    };
    let merge = merging(node, state, you, &checks, &review, &rules);
    Some(PullRequest {
        id: text(&node["id"])?,
        host: host.to_owned(),
        repo,
        number: node["number"].as_u64()?,
        url: text(&node["url"])?,
        title: text(&node["title"]).unwrap_or_default(),
        state,
        head,
        base,
        additions: node["additions"].as_u64().unwrap_or(0),
        deletions: node["deletions"].as_u64().unwrap_or(0),
        files: node["changedFiles"].as_u64().unwrap_or(0),
        opened_at: time(&node["createdAt"]).unwrap_or(0),
        ended_at: time(&node["mergedAt"]).or_else(|| time(&node["closedAt"])),
        merged_by: text(&node["mergedBy"]["login"]),
        checks,
        review,
        merge,
        read_at,
    })
}

/// What the base branch asks for, from its rules and its older protection.
#[derive(Debug, Default)]
struct Rules {
    checks: BTreeSet<String>,
    approvals: u64,
    conversations: bool,
    /// The methods left, when a rule names them.
    methods: Option<Vec<Method>>,
}

impl Rules {
    fn of(base: &Value) -> Rules {
        let old = &base["refUpdateRule"];
        let mut rules = Rules {
            checks: list(&old["requiredStatusCheckContexts"])
                .filter_map(text)
                .collect(),
            approvals: old["requiredApprovingReviewCount"].as_u64().unwrap_or(0),
            conversations: old["requiresConversationResolution"] == true,
            methods: None,
        };
        let mut linear = old["requiresLinearHistory"] == true;
        for rule in list(&base["rules"]["nodes"]) {
            linear |= rule["type"] == "REQUIRED_LINEAR_HISTORY";
            let has = &rule["parameters"];
            let checks = list(&has["requiredStatusChecks"]);
            rules
                .checks
                .extend(checks.filter_map(|c| text(&c["context"])));
            let approvals = has["requiredApprovingReviewCount"].as_u64().unwrap_or(0);
            rules.approvals = rules.approvals.max(approvals);
            rules.conversations |= has["requiredReviewThreadResolution"] == true;
            if has["allowedMergeMethods"].is_array() {
                let allowed: Vec<_> = list(&has["allowedMergeMethods"])
                    .filter_map(method)
                    .collect();
                rules.only(&allowed);
            }
        }
        if linear {
            rules.only(&[Method::Squash, Method::Rebase]);
        }
        rules
    }

    fn only(&mut self, methods: &[Method]) {
        match &mut self.methods {
            Some(left) => left.retain(|m| methods.contains(m)),
            None => self.methods = Some(methods.to_vec()),
        }
    }
}

fn method(value: &Value) -> Option<Method> {
    match value.as_str()? {
        "SQUASH" => Some(Method::Squash),
        "MERGE" => Some(Method::Merge),
        "REBASE" => Some(Method::Rebase),
        _ => None,
    }
}

/// The checks in the order they are shown: of one that ran twice for the
/// same event the later, and those the base asks for that never reported.
fn checks<'a>(nodes: impl Iterator<Item = &'a Value>, rules: &Rules) -> Vec<Check> {
    let mut seen: Vec<((String, String, String), Check)> = Vec::new();
    for node in nodes {
        let Some(check) = check(node) else { continue };
        let run = &node["checkSuite"]["workflowRun"];
        let key = (
            check.name.clone(),
            check.workflow.clone().unwrap_or_default(),
            text(&run["event"]).unwrap_or_default(),
        );
        match seen.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) if old.started_at <= check.started_at => *old = check,
            Some(_) => {}
            None => seen.push((key, check)),
        }
    }
    let mut checks: Vec<Check> = seen.into_iter().map(|(_, check)| check).collect();
    for name in &rules.checks {
        match checks.iter_mut().filter(|c| c.name == *name).count() {
            0 => checks.push(Check {
                name: name.clone(),
                workflow: None,
                state: CheckState::Waiting,
                cancelled: false,
                required: true,
                started_at: None,
                ended_at: None,
                url: None,
                log: None,
                summary: None,
            }),
            _ => checks
                .iter_mut()
                .filter(|c| c.name == *name)
                .for_each(|c| c.required = true),
        }
    }
    checks.sort_by(|a, b| (a.state, &a.name).cmp(&(b.state, &b.name)));
    checks
}

fn check(node: &Value) -> Option<Check> {
    if node["__typename"] == "StatusContext" {
        let at = time(&node["createdAt"]);
        let state = match node["state"].as_str().unwrap_or_default() {
            "SUCCESS" => CheckState::Passed,
            "PENDING" => CheckState::Running,
            "EXPECTED" => CheckState::Waiting,
            _ => CheckState::Failed,
        };
        return Some(Check {
            name: text(&node["context"])?,
            workflow: None,
            state,
            cancelled: false,
            required: node["isRequired"] == true,
            started_at: at,
            ended_at: None,
            url: text(&node["targetUrl"]),
            log: None,
            summary: text(&node["description"]),
        });
    }
    let conclusion = node["conclusion"].as_str();
    let state = match (node["status"].as_str().unwrap_or_default(), conclusion) {
        ("IN_PROGRESS", _) => CheckState::Running,
        ("COMPLETED", Some("SUCCESS" | "NEUTRAL")) => CheckState::Passed,
        ("COMPLETED", Some("SKIPPED" | "STALE")) => CheckState::Skipped,
        ("COMPLETED", Some("ACTION_REQUIRED")) => CheckState::Waiting,
        ("COMPLETED", _) => CheckState::Failed,
        // Queued, requested, waiting, pending, and what is added later.
        _ => CheckState::Waiting,
    };
    let url = text(&node["detailsUrl"]);
    let suite = &node["checkSuite"];
    let log = (suite["app"]["slug"] == "github-actions")
        .then(|| job(url.as_deref()?, node["databaseId"].as_u64()?))
        .flatten();
    Some(Check {
        name: text(&node["name"])?,
        workflow: text(&suite["workflowRun"]["workflow"]["name"]),
        state,
        cancelled: conclusion == Some("CANCELLED"),
        required: node["isRequired"] == true,
        started_at: time(&node["startedAt"]),
        ended_at: time(&node["completedAt"]),
        url,
        log,
        summary: text(&node["title"]),
    })
}

/// The job of `https://<host>/<owner>/<repo>/actions/runs/…/job/<id>`. The
/// repository becomes part of a path, so only a plain name counts.
fn job(url: &str, id: u64) -> Option<Job> {
    let mut parts = url.split_once("://")?.1.split('/').skip(1);
    let (owner, name) = (parts.next()?, parts.next()?);
    let plain = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (parts.next() == Some("actions") && plain(owner) && plain(name)).then(|| Job {
        repo: format!("{owner}/{name}"),
        id,
    })
}

fn review(node: &Value) -> Review {
    let decision = match node["reviewDecision"].as_str() {
        Some("CHANGES_REQUESTED") => Decision::ChangesRequested,
        Some("APPROVED") => Decision::Approved,
        Some(_) => Decision::Required,
        None => Decision::None,
    };
    let reviews = || {
        list(&node["latestOpinionatedReviews"]["nodes"])
            .filter(|r| r["state"] == "APPROVED" || r["state"] == "CHANGES_REQUESTED")
    };
    // Without a rule on reviews GitHub decides nothing; the reviews still
    // say something.
    let decision = match decision {
        Decision::None if reviews().any(|r| r["state"] == "CHANGES_REQUESTED") => {
            Decision::ChangesRequested
        }
        Decision::None if reviews().next().is_some() => Decision::Approved,
        other => other,
    };
    Review {
        decision,
        reviewers: reviews().count(),
        approvals: reviews()
            .filter(|r| r["state"] == "APPROVED" && r["authorCanPushToRepository"] == true)
            .count(),
        changes_at: reviews()
            .filter(|r| r["state"] == "CHANGES_REQUESTED")
            .filter_map(|r| time(&r["submittedAt"]))
            .max(),
        open_threads: list(&node["reviewThreads"]["nodes"])
            .filter(|t| t["isResolved"] == false)
            .count(),
    }
}

fn merging(
    node: &Value,
    state: PrState,
    you: &str,
    checks: &[Check],
    review: &Review,
    rules: &Rules,
) -> Merging {
    let repo = &node["repository"];
    let status = node["mergeStateStatus"].as_str().unwrap_or("UNKNOWN");
    let open = state == PrState::Open;
    let ready = open && matches!(status, "CLEAN" | "HAS_HOOKS" | "UNSTABLE");
    let queue = node["isMergeQueueEnabled"] == true;
    let request = &node["autoMergeRequest"];
    let on = request.is_object().then(|| {
        let by = text(&request["enabledBy"]["login"]);
        AutoMerge {
            by_you: by.as_deref() == Some(you),
            by,
            method: method(&request["mergeMethod"]).unwrap_or(Method::Merge),
        }
    });
    let allowed = [
        (Method::Squash, "squashMergeAllowed"),
        (Method::Merge, "mergeCommitAllowed"),
        (Method::Rebase, "rebaseMergeAllowed"),
    ];
    let methods: Vec<Method> = allowed
        .into_iter()
        .filter(|(m, key)| {
            repo[*key] == true && rules.methods.as_ref().is_none_or(|left| left.contains(m))
        })
        .map(|(m, _)| m)
        .collect();
    let first = method(&repo["viewerDefaultMergeMethod"]).filter(|m| methods.contains(m));
    let writes = matches!(
        repo["viewerPermission"].as_str(),
        Some("ADMIN" | "MAINTAIN" | "WRITE")
    );
    let blocked = if state == PrState::Draft {
        Some(Impossible::Draft)
    } else if !open {
        None
    } else if !writes {
        Some(Impossible::NoAccess)
    } else if ready || on.is_some() {
        None
    } else if repo["autoMergeAllowed"] != true {
        Some(Impossible::OffInRepository)
    } else if status != "UNKNOWN" && node["viewerCanEnableAutoMerge"] != true {
        Some(Impossible::Other)
    } else {
        None
    };
    let event = list(&node["timelineItems"]["nodes"]).last();
    let turned_off = event.filter(|_| on.is_none()).and_then(|e| {
        let by = text(&e["disabler"]["login"]);
        let person = e["reasonCode"] == "manually_disabled";
        Some(TurnedOff {
            at: time(&e["createdAt"])?,
            by_you: person && by.as_deref() == Some(you),
            by: by.filter(|_| person),
            reason: text(&e["reason"]).filter(|_| !person),
        })
    });
    Merging {
        ready,
        unknown: open && status == "UNKNOWN",
        conflict: open && status == "DIRTY",
        on,
        waits: if open && !ready && status != "UNKNOWN" {
            waits(status, checks, review, rules)
        } else {
            Vec::new()
        },
        method: first.or(methods.first().copied()),
        methods,
        queue,
        queued: node["isInMergeQueue"] == true,
        blocked,
        turned_off,
    }
}

/// What holds the merge, the user's own work first.
fn waits(status: &str, checks: &[Check], review: &Review, rules: &Rules) -> Vec<Wait> {
    let mut waits = Vec::new();
    if status == "DIRTY" {
        waits.push(Wait::Conflict);
    }
    let done = [CheckState::Passed, CheckState::Skipped];
    let required = checks
        .iter()
        .filter(|c| c.required && !done.contains(&c.state));
    waits.extend(required.map(|c| Wait::Check(c.name.clone(), c.state)));
    if review.decision == Decision::ChangesRequested {
        waits.push(Wait::Changes);
    }
    let missing = rules.approvals.saturating_sub(review.approvals as u64);
    // The owners of the code may have to agree although enough did.
    let owners = u64::from(review.decision == Decision::Required);
    if missing.max(owners) > 0 {
        waits.push(Wait::Approvals(missing.max(owners)));
    }
    if rules.conversations && review.open_threads > 0 {
        waits.push(Wait::Conversations(review.open_threads));
    }
    if status == "BEHIND" {
        waits.push(Wait::Behind);
    }
    if waits.is_empty() {
        waits.push(Wait::Rules);
    }
    waits
}

fn threads(node: &Value) -> Threads {
    let author = |c: &Value| text(&c["author"]["login"]).unwrap_or_else(|| "ghost".into());
    let bot = |c: &Value| c["author"]["__typename"] == "Bot";
    let mut open: Vec<Thread> = list(&node["reviewThreads"]["nodes"])
        .filter(|t| t["isResolved"] == false)
        .filter_map(|t| {
            let mut comments = list(&t["comments"]["nodes"]);
            let first = comments.next()?;
            let line = t["line"].as_u64().or(t["originalLine"].as_u64());
            let hunk = first["diffHunk"].as_str().unwrap_or_default();
            Some(Thread {
                id: text(&t["id"])?,
                place: Some((text(&t["path"])?, line.and_then(|l| u32::try_from(l).ok()))),
                // The hunk ends with the line, after its sign.
                line_text: hunk
                    .lines()
                    .last()
                    .filter(|l| !l.starts_with("@@"))
                    .and_then(|l| l.get(1..))
                    .map(str::to_owned),
                author: author(first),
                bot: bot(first),
                text: text(&first["body"]).unwrap_or_default(),
                url: text(&first["url"]),
                replies: comments
                    .map(|c| Reply {
                        author: author(c),
                        text: text(&c["body"]).unwrap_or_default(),
                    })
                    .collect(),
            })
        })
        .collect();
    open.sort_by(|a, b| a.place.cmp(&b.place));
    let whole = list(&node["reviews"]["nodes"]).chain(list(&node["comments"]["nodes"]));
    let general = whole
        .filter(|c| c["isMinimized"] != true)
        .filter_map(|c| {
            Some(Thread {
                id: text(&c["id"])?,
                place: None,
                line_text: None,
                author: author(c),
                bot: bot(c),
                text: text(&c["body"])?,
                url: text(&c["url"]),
                replies: Vec::new(),
            })
        })
        .collect();
    Threads {
        open,
        general,
        more: node["reviewThreads"]["pageInfo"]["hasNextPage"] == true
            || node["comments"]["pageInfo"]["hasPreviousPage"] == true,
    }
}

/// `2026-12-02T18:44:07Z` in Unix milliseconds.
fn time(value: &Value) -> Option<u64> {
    let text = value.as_str()?;
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days since 1970, counting years from March.
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    u64::try_from(seconds * 1_000).ok()
}

#[cfg(test)]
mod tests;
