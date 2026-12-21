//! Repository discovery, independent of transport. Ranking a match never changes its board rank (#505–#508).
use crate::list::{List, Repo};
use crate::render::{encode, PAGE_SIZE};
use crate::route::{route, Route};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const BASE: &str = "https://risingrepos.com/api";
pub type Query = [(String, String)];

pub fn param<'a>(query: &'a Query, key: &str) -> &'a str {
    query.iter().find(|p| p.0 == key).map(|p| p.1.as_str()).unwrap_or("")
}

pub fn link(path: &str, query: &Query, page: usize) -> String {
    let mut parts: Vec<_> = query
        .iter()
        .filter(|p| p.0 != "page" && !p.1.is_empty())
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect();
    if page > 1 {
        parts.push(format!("page={page}"));
    }
    format!("{BASE}/{path}{}{}", if parts.is_empty() { "" } else { "?" }, parts.join("&"))
}

fn group(path: &str) -> Value {
    json!({"topic":path,"url":format!("{BASE}/discover?topic={}",encode(path))})
}

// Only the first fifty rows are in the dated page without scripts (rising-repos-site#518).
fn board_url(day: &str, rank: u32) -> String {
    let page = if rank > 50 { "more/" } else { "" };
    format!("https://risingrepos.com/days/{day}/{page}")
}

pub fn record(repo: Repo, full: bool) -> Value {
    let Some(d) = repo.detail else { return Value::Null };
    let name = repo.full_name;
    let (day, rank) = repo.history.best().unwrap_or((repo.last_board_day, repo.last_rank));
    let mut data = json!({
        "repository":name,"github_id":d.id,"language":repo.language,"stars":repo.stars,
        "last_board_day":repo.last_board_day,"last_rank":repo.last_rank,
        "owner_description":repo.description,"generated_headline":repo.headline,
        "topics":d.topics.iter().map(|t|group(t)).collect::<Vec<_>>(),
        "github_url":format!("https://github.com/{name}"),
        "profile_url":format!("{BASE}/profile/{}",d.id),
        "board_url":board_url(repo.last_board_day,repo.last_rank),
        "best_rank":rank,"first_best_day":day,"best_board_url":board_url(day,rank),"board_count":repo.appearances
    });
    if full {
        data["history"] = repo
            .history
            .days()
            .map(|(date, n)| json!({"day":date,"rank":n,"url":board_url(date,n)}))
            .collect();
        data["generated_summary"] = json!(repo.summary);
        data["license"] = json!(d.license);
        data["pushed_at"] = json!(d.pushed_at);
        data["gained_1_day"] = json!(d.gained);
        data["recent_forks"] = json!(d.forks);
    }
    data
}

pub fn lookup<'a>(list: &'a List, key: &str) -> Option<Repo<'a>> {
    if let Ok(id) = key.parse::<u64>() {
        list.repos().find(|r| r.detail.is_some_and(|d| d.id == id))
    } else {
        let (owner, name) = key.split_once('/')?;
        crate::search::find(list, owner, name)
    }
}

pub fn profile(list: &List, key: &str) -> Option<Value> {
    lookup(list, key).map(|r| record(r, true))
}

pub const RELATED_LIMIT: usize = 10;

/// Keep only the ten best neighbours, in catalogue order within ties (#20). Both the tool and Search
/// need the same topic paths. Only the final ten need a profile.
pub fn similar(list: &List, repo: Repo) -> Value {
    let mut hits: Vec<(Repo, Vec<&String>)> = Vec::with_capacity(RELATED_LIMIT);
    if let Some(source) = repo.detail.filter(|d| !d.topics.is_empty()) {
        for other in list.repos() {
            let Some(info) = other.detail else { continue };
            if info.id == source.id {
                continue;
            }
            let matching = info.topics.iter().filter(|t| source.topics.contains(t));
            let count = matching.clone().count();
            if count == 0 {
                continue;
            }
            let at = hits.partition_point(|(_, paths)| paths.len() >= count);
            if at < RELATED_LIMIT {
                if hits.len() == RELATED_LIMIT {
                    hits.pop();
                }
                hits.insert(at, (other, matching.collect()));
            }
        }
    }
    let results: Vec<_> = hits
        .into_iter()
        .map(|(other, shared)| json!({"shared_topics":shared,"profile":record(other,false)}))
        .collect();
    json!({"repository":repo.full_name,"results":results,"as_of":list.oldest_of_newest_days(1)})
}

/// The numeric id survives a rename. Return the source topics too, so an empty list can be explained (#20).
pub fn related(list: &List, key: &str) -> Option<Value> {
    if !key.bytes().all(|b| b.is_ascii_digit()) || key.parse::<u64>().ok()? == 0 {
        return None;
    }
    let repo = lookup(list, key)?;
    let detail = repo.detail?;
    let mut data = similar(list, repo);
    data["github_id"] = json!(detail.id);
    data["topics"] = json!(detail.topics);
    Some(data)
}

// A weaker result can never silently lose the platform or deployment model the visitor asked for (#516).
fn required(word: &str) -> bool {
    matches!(
        word,
        "windows"
            | "win11"
            | "win10"
            | "linux"
            | "android"
            | "ios"
            | "mac"
            | "macos"
            | "ubuntu"
            | "debian"
            | "freebsd"
            | "ipad"
            | "iphone"
            | "web"
            | "self-hosted"
            | "selfhosted"
            | "offline"
            | "local"
    )
}

#[derive(Default)]
struct Evidence {
    score: usize,
    why: Vec<String>,
    omitted: Vec<String>,
}

fn evidence(repo: Repo, words: &[String], intent: bool, allowance: usize) -> Option<Evidence> {
    let detail = repo.detail?;
    if words.is_empty() {
        return Some(Evidence::default());
    }
    let (name, description) = repo.haystack.split_once(' ')?;
    let mut fields = detail.keywords.splitn(3, '\t');
    let headline = fields.next()?;
    let topics = fields.next()?;
    let summary = fields.next()?;
    let sources = [
        ("name", name, 10),
        ("generated headline", headline, 8),
        ("topic", topics, 7),
        ("owner description", description, 5),
        ("generated summary", summary, 2),
    ];
    let mut score = 0;
    let mut why = Vec::new();
    let mut omitted = Vec::new();
    for word in words {
        let mut best = None;
        for (source, text, weight) in sources {
            if let Some(term) =
                std::iter::once(word.as_str()).chain(alternatives(word, intent).iter().copied()).find(|&s| text.contains(s))
            {
                let points = weight + usize::from(term == word) * 2;
                if best.is_none_or(|(n, _, _)| points > n) {
                    best = Some((points, term, source));
                }
                if points >= 10 {
                    break;
                }
            }
        }
        let Some((points, term, source)) = best else {
            if omitted.len() == allowance || required(word) {
                return None;
            }
            omitted.push(word.clone());
            continue;
        };
        score += points;
        why.push(if word == term { format!("{word} in {source}") } else { format!("{word} via {term} in {source}") });
    }
    if words.len() == 1 && (name == words[0] || name.split_once('/').is_some_and(|(_, n)| n == words[0])) {
        score += 20;
    }
    // A headline that explains the whole job is stronger evidence than unrelated mentions across several fields.
    if words.len() > 1
        && words.iter().all(|w| headline.contains(w) || alternatives(w, intent).iter().any(|term| headline.contains(term)))
    {
        score += 6;
        if intent
            && words.iter().any(|w| matches!(w.as_str(), "performance" | "faster"))
            && alternatives("performance", true).iter().any(|term| headline.contains(term))
        {
            score += 6;
            why.push("optimisation task in generated headline".into());
        }
    }
    if !omitted.is_empty() {
        // Prefer a project classified for the job over one which mentions it in passing.
        score += 5 * words.iter().filter(|word| topics.contains(word.as_str())).count();
    }
    Some(Evidence { score, why, omitted })
}

// Each related term can satisfy just its own concept. A separate platform, language or other word still has to match.
fn alternatives(word: &str, intent: bool) -> &'static [&'static str] {
    if !intent {
        return &[];
    }
    match word {
        "performance" | "faster" | "optimize" | "optimise" | "optimization" | "optimisation" => {
            &["optimiz", "optimis", "tuning", "debloat", "bloatware", "tweak", "cleanup"]
        }
        "debloat" | "debloating" | "bloatware" => &["debloat", "bloatware", "uninstall"],
        "cleanup" | "cleaning" => &["cleaner", "cleanup", "disk space", "junk files"],
        "monitoring" | "monitor" => &["monitor", "observability", "metrics", "telemetry"],
        "sync" | "synchronise" | "synchronize" => &["sync", "replication", "mirroring"],
        "photos" | "pictures" | "images" => &["photo", "image", "picture"],
        "documents" | "document" => &["document", "pdf"],
        "offline" | "local" => &["offline", "on-device", "local-first", "runs locally"],
        "self-hosted" | "selfhosted" => &["self-host", "self host", "selfhost"],
        "backup" | "backups" => &["backup", "back up", "snapshot"],
        "mac" | "macos" => &["macos", "mac os", "os x"],
        _ => &[],
    }
}

fn terms(words: Vec<String>) -> Vec<String> {
    let kept: Vec<_> = words
        .iter()
        .map(|s| s.trim_matches(['?', ',', '!', '"']))
        .filter(|s| {
            !matches!(
                *s,
                "a" | "an"
                    | "the"
                    | "for"
                    | "to"
                    | "that"
                    | "which"
                    | "what"
                    | "find"
                    | "me"
                    | "my"
                    | "on"
                    | "of"
                    | "and"
                    | "can"
                    | "tools"
                    | "projects"
                    | "repositories"
                    | "improving"
                    | "improve"
                    | "help"
                    | "with"
                    | "are"
                    | "some"
                    | "is"
                    | ""
            )
        })
        .map(str::to_string)
        .collect();
    if kept.is_empty() {
        words
    } else {
        kept
    }
}

fn paging(list: &List, path: &str, query: &Query, page: usize, total: usize, results: Vec<Value>) -> Value {
    json!({"as_of":list.oldest_of_newest_days(1),"total":total,"page":page,"page_size":PAGE_SIZE,
        "archive_size":list.repos().count(),
        "previous":(page>1).then(||link(path,query,page-1)),
        "next":(page.saturating_mul(PAGE_SIZE)<total).then(||link(path,query,page+1)),
        "results":results})
}

// Bound the work and response to ten visible nodes and at most 45 connections (#17).
pub const GRAPH_SIZE: usize = 10;
const _: () = assert!(GRAPH_SIZE <= u16::BITS as usize);

fn graph_label(path: &str, subjects: bool) -> &str {
    if subjects {
        path.split_once(" > ").map_or(path, |(name, _)| name)
    } else {
        path
    }
}

fn graph(hits: &[(Evidence, Repo<'_>)], selected: &[&str], kind: &str, page: usize) -> Value {
    use std::cmp::Reverse;
    use std::collections::HashMap;

    let subjects = kind == "subjects";
    let mut counts = HashMap::new();
    // Remembering the last matching row counts two paths under the same subject only once (#17).
    for (row, (_, repo)) in hits.iter().enumerate() {
        let Some(detail) = repo.detail else { continue };
        for path in &detail.topics {
            let (count, last) = counts.entry(graph_label(path, subjects)).or_insert((0usize, usize::MAX));
            if *last != row {
                *count += 1;
                *last = row;
            }
        }
    }
    let mut choices: Vec<_> = counts
        .into_iter()
        .filter(|(name, _)| !selected.iter().any(|s| name.eq_ignore_ascii_case(graph_label(s, subjects))))
        .map(|(name, (count, _))| (Reverse(count), name))
        .collect();
    let total = choices.len();
    let start = (page - 1).saturating_mul(GRAPH_SIZE).min(total);
    // Partition around the requested window. Only the visible choices need a complete order.
    if start > 0 && start < total {
        choices.select_nth_unstable(start);
    }
    let visible = &mut choices[start..];
    if visible.len() > GRAPH_SIZE {
        visible.select_nth_unstable(GRAPH_SIZE);
    }
    let end = visible.len().min(GRAPH_SIZE);
    let visible = &mut visible[..end];
    visible.sort_unstable();
    let nodes: Vec<_> = visible.iter().map(|(Reverse(count), name)| json!({"topic":name,"count":count})).collect();

    // A bit per visible label also deduplicates subjects. Count only pairs present together on one repository.
    let mut shared = [[0usize; GRAPH_SIZE]; GRAPH_SIZE];
    if nodes.len() > 1 {
        let slots: HashMap<_, _> = visible.iter().enumerate().map(|(i, (_, name))| (*name, i)).collect();
        for (_, repo) in hits {
            let Some(detail) = repo.detail else { continue };
            let mut mask = 0u16;
            for path in &detail.topics {
                if let Some(&slot) = slots.get(graph_label(path, subjects)) {
                    mask |= 1 << slot;
                }
            }
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let mut rest = mask;
                while rest != 0 {
                    shared[i][rest.trailing_zeros() as usize] += 1;
                    rest &= rest - 1;
                }
            }
        }
    }
    let mut edges = Vec::new();
    for (i, row) in shared.iter().enumerate() {
        for (j, &count) in row.iter().enumerate().skip(i + 1) {
            if count != 0 {
                edges.push([i, j, count]);
            }
        }
    }
    json!({"kind":kind,"page":page,"page_size":GRAPH_SIZE,"total":total,"nodes":nodes,"edges":edges})
}

pub fn discover(list: &List, query: &Query) -> Value {
    let Route::Search(ask) = route("/api/search", query) else { unreachable!() };
    let intent = param(query, "mode") != "literal";
    let words = if intent {
        let raw = param(query, "q")
            .split_whitespace()
            .filter(|s| s.chars().any(char::is_alphanumeric))
            .map(crate::list::lowercase)
            .collect();
        let mut parsed = Vec::new();
        for word in terms(raw) {
            if !parsed.contains(&word) {
                parsed.push(word);
            }
            if parsed.len() == crate::route::WORD_LIMIT {
                break;
            }
        }
        parsed
    } else {
        ask.words
    };
    // Borrow the selections once. A repository must match them all before it can affect partial matches (#16).
    let selected: Vec<&str> = query
        .iter()
        .filter(|(key, value)| key == "topic" && !value.is_empty())
        .map(|(_, value)| value.as_str())
        .collect();
    let since = ask.since.and_then(|n| list.oldest_of_newest_days(n));
    let mut filters = crate::filters::Filters::new(list, query, since);
    let counting = filters.as_ref().is_some_and(|f| f.counting);
    let mut hits = Vec::new();
    // Keep only the closest tier across the entire filtered catalogue. Finding a full match discards every
    // suggestion, including those on later pages. Short queries cannot become one-word searches.
    let maximum = if intent { words.len() / 3 } else { 0 };
    let mut allowance = maximum;
    for repo in list.repos().take_while(|r| counting || since.is_none_or(|day| r.last_board_day >= day)) {
        if !counting && ask.lang.as_ref().is_some_and(|lang| !crate::search::same_language(lang, repo.language)) {
            continue;
        }
        if !selected.is_empty()
            && !repo.detail.is_some_and(|d| {
                selected.iter().all(|topic| {
                    d.topics.iter().any(|t| {
                        t.eq_ignore_ascii_case(topic)
                            || t.split_once(" > ").is_some_and(|(domain, _)| domain.eq_ignore_ascii_case(topic))
                    })
                })
            })
        {
            continue;
        }
        // Count each alternative with the same text rules a new search for it would use (#22).
        let choices = if let Some(f) = &filters {
            let Some(row) = f.choices(repo) else { continue };
            Some(row)
        } else {
            None
        };
        if let Some(found) = evidence(repo, &words, intent, if counting { maximum } else { allowance }) {
            if let (Some(f), Some(row)) = (&mut filters, choices) {
                if !f.retain(row, found.omitted.len()) || found.omitted.len() > allowance {
                    continue;
                }
            }
            if found.omitted.len() < allowance {
                allowance = found.omitted.len();
                hits.clear();
            }
            hits.push((found, repo));
        }
    }
    let connections = match param(query, "graph") {
        kind @ ("subjects" | "topics") => {
            let page = param(query, "graph_page").parse::<usize>().unwrap_or(1).max(1);
            Some(graph(&hits, &selected, kind, page))
        }
        _ => None,
    };
    // Sort the entire match set before taking a page. Stable ties keep board order (rising-repos-site#533).
    use std::cmp::Reverse;
    let mut name_matches = None;
    match param(query, "order") {
        "newest" => {}
        "stars" => hits.sort_by_key(|(_, r)| Reverse(r.stars)),
        "boards" => hits.sort_by_key(|(_, r)| Reverse(r.appearances)),
        "best" => hits.sort_by_key(|(_, r)| r.best_rank),
        "name" => {
            let in_name = |r: &Repo| {
                let name = r.haystack.split_once(' ').unwrap().0;
                !words.is_empty() && words.iter().all(|word| name.contains(word))
            };
            hits.sort_by_key(|(_, r)| !in_name(r));
            name_matches = Some(hits.iter().take_while(|(_, r)| in_name(r)).count());
        }
        _ => hits.sort_by_key(|hit| Reverse(hit.0.score)),
    }
    let total = hits.len();
    let results = hits
        .into_iter()
        .skip((ask.page - 1).saturating_mul(PAGE_SIZE))
        .take(PAGE_SIZE)
        .map(|(found, r)| {
            let mut value = record(r, false);
            value["matched"] = json!(found.why);
            if !found.omitted.is_empty() {
                value["omitted"] = json!(found.omitted);
            }
            value
        })
        .collect();
    let mut answer = paging(list, "discover", query, ask.page, total, results);
    if let Some(f) = filters.filter(|f| f.counting) {
        answer["facets"] = f.totals();
    }
    if let Some(data) = connections {
        answer["graph"] = data;
    }
    if let Some(count) = name_matches {
        answer["name_matches"] = json!(count);
    }
    answer["relaxed"] = json!(total > 0 && allowance > 0);
    answer
}

pub fn topics(list: &List, query: &Query) -> Value {
    let q = param(query, "q").to_lowercase();
    let page = param(query, "page").parse::<usize>().unwrap_or(1).max(1);
    let mut grouped = 0;
    let mut counts = BTreeMap::new();
    for d in list.repos().filter_map(|r| r.detail) {
        if !d.topics.is_empty() {
            grouped += 1;
        }
        for t in &d.topics {
            *counts.entry(t.as_str()).or_insert(0usize) += 1;
        }
    }
    // A visitor who cannot submit a form can jump past the first page of topics (rising-repos-site#526).
    let subjects = if q.is_empty() && page == 1 {
        counts
            .keys()
            .filter_map(|t| t.split_once(" > ").map(|(subject, _)| subject))
            .filter(|s| !s.is_empty() && s.chars().count() <= crate::route::QUERY_LIMIT)
            .collect::<BTreeSet<_>>()
    } else {
        BTreeSet::new()
    };
    let items: Vec<_> = counts.into_iter().filter(|(t, _)| q.is_empty() || t.to_lowercase().contains(&q)).collect();
    let total = items.len();
    let mut remaining = items.into_iter().skip((page - 1).saturating_mul(PAGE_SIZE));
    let results = remaining
        .by_ref()
        .take(PAGE_SIZE)
        .map(|(t, n)| {
            let mut value = group(t);
            value["count"] = json!(n);
            value
        })
        .collect();
    let mut data = paging(list, "topics", query, page, total, results);
    data["classified_repositories"] = json!(grouped);
    // Keep the preview in exactly the order the next page will show (rising-repos-site#528).
    if !q.is_empty() && data["next"].is_string() {
        data["next_topics"] = remaining.take(PAGE_SIZE).map(|(topic, _)| json!(topic)).collect();
    }
    if !subjects.is_empty() {
        data["subjects"] = subjects
            .into_iter()
            .map(|name| json!({"name":name,"url":format!("{BASE}/topics?q={}",encode(name))}))
            .collect();
    }
    data
}
