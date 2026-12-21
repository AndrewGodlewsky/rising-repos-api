//! Anonymised retrieval misses, so that synonyms, topics and benchmarks follow evidence (#26).
//!
//! An event is built only from a handful of named query parameters, a lookup key and a result count. It never sees
//! the request, so no address, cookie, header or other identifier of a visitor can reach it. Every text field is
//! scrubbed: e-mail addresses, links, network addresses, long numbers and anything shaped like a credential are
//! replaced, the rest is lowercased and cut to 100 characters. A query that found plain results is counted without
//! its text. Events go to a Workers Analytics Engine dataset after the answer, and any failure is ignored, so
//! recording can neither slow nor break an answer. See `docs/telemetry.md`.
use crate::discovery::{param, Query};
use serde_json::Value;

/// The Analytics Engine binding. Until a deploy declares it, nothing is recorded.
pub const BINDING: &str = "RETRIEVAL";

/// How many characters of each text field are kept.
const LIMIT: usize = 100;

#[derive(Debug, Default, PartialEq)]
pub struct Event {
    /// `hit`, `zero`, `relaxed` or `not_found`.
    pub outcome: &'static str,
    /// `discover`, `search`, `mcp:search_repositories`, `profile` or `repo`.
    pub endpoint: &'static str,
    pub q: String,
    pub lang: String,
    pub topic: String,
    pub mode: &'static str,
    pub omitted: String,
    /// The `owner/name` or numeric ID a lookup asked for.
    pub key: String,
    pub total: u64,
}

impl Event {
    /// The blobs, in the order `docs/telemetry.md` names them: `blob1` is the outcome, through `blob8`, the key.
    pub fn blobs(&self) -> [&str; 8] {
        [self.outcome, self.endpoint, &self.q, &self.lang, &self.topic, self.mode, &self.omitted, &self.key]
    }
}

/// A discovery answer, from `/api/discover` or the `search_repositories` tool. Only a miss keeps the query's text.
pub fn discovery(endpoint: &'static str, query: &Query, data: &Value) -> Event {
    let total = data["total"].as_u64().unwrap_or(0);
    let relaxed = data["relaxed"] == true;
    let outcome = match (total, relaxed) {
        (0, _) => "zero",
        (_, true) => "relaxed",
        _ => "hit",
    };
    let mut event = Event { outcome, endpoint, total, ..Event::default() };
    if outcome == "hit" {
        return event;
    }
    event.q = scrub(param(query, "q"));
    event.lang = scrub(param(query, "lang"));
    let topics: Vec<&str> =
        query.iter().filter(|(k, v)| k == "topic" && !v.is_empty()).map(|(_, v)| v.as_str()).collect();
    event.topic = scrub(&topics.join(" | "));
    event.mode = if param(query, "mode") == "literal" { "literal" } else { "intent" };
    if relaxed {
        let mut omitted: Vec<&str> = Vec::new();
        for word in
            data["results"].as_array().into_iter().flatten().flat_map(|r| r["omitted"].as_array().into_iter().flatten())
        {
            if let Some(word) = word.as_str().filter(|w| !omitted.contains(w)) {
                omitted.push(word);
            }
        }
        event.omitted = scrub(&omitted.join(" "));
    }
    event
}

/// The `search_repositories` tool's answer to `call`. Other tools, and failed calls, are not recorded.
pub fn tool(call: &Value, answer: &Value) -> Option<Event> {
    if call["params"]["name"] != "search_repositories" || answer["result"]["isError"] != false {
        return None;
    }
    let arguments = call["params"]["arguments"].as_object()?;
    let query: Vec<(String, String)> = ["q", "lang", "topic", "mode"]
        .into_iter()
        .filter_map(|key| arguments.get(key).and_then(Value::as_str).map(|v| (key.to_string(), v.to_string())))
        .collect();
    Some(discovery("mcp:search_repositories", &query, &answer["result"]["structuredContent"]))
}

/// The original search, which never relaxes.
pub fn search(query: &Query, total: usize) -> Event {
    let mut event = Event { outcome: "hit", endpoint: "search", total: total as u64, ..Event::default() };
    if total == 0 {
        event.outcome = "zero";
        event.q = scrub(param(query, "q"));
        event.lang = scrub(param(query, "lang"));
        event.mode = "literal";
    }
    event
}

/// A profile or rank history asked for by a name or ID the archive does not hold.
pub fn missing(endpoint: &'static str, key: &str) -> Event {
    Event { outcome: "not_found", endpoint, key: scrub(key), ..Event::default() }
}

/// Record `event` once the answer is on its way. Without the binding, or if the write fails, nothing is recorded and
/// nothing else changes: the dataset's write call reports a failure rather than throwing.
pub fn emit(env: &worker::Env, context: &worker::Context, event: Event) {
    let Ok(dataset) = env.analytics_engine(BINDING) else { return };
    context.wait_until(async move {
        let point = worker::AnalyticsEngineDataPointBuilder::new()
            .indexes([event.endpoint])
            .add_double(event.total as f64)
            .blobs(event.blobs())
            .build();
        let _ = dataset.write_data_point(&point);
    });
}

/// `text` with anything that could identify a person or unlock an account replaced, lowercased, and cut to 100
/// characters.
pub fn scrub(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().map(redact).collect();
    let joined = crate::list::lowercase(&words.join(" "));
    joined.chars().filter(|c| !c.is_control()).take(LIMIT).collect()
}

fn redact(word: &str) -> &str {
    let lower = word.to_ascii_lowercase();
    let core = lower.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if word.contains('@') {
        "[email]"
    } else if lower.contains("://") || core.starts_with("www.") || host_and_path(core) {
        "[url]"
    } else if ipv4(core) || ipv6(core) {
        "[ip]"
    } else if credential(core) {
        "[token]"
    } else if longest_digits(core) >= 7 {
        "[number]"
    } else {
        word
    }
}

/// `example.com/path`: a dotted name ending in letters, then a slash.
fn host_and_path(word: &str) -> bool {
    word.split_once('/').is_some_and(|(host, _)| {
        host.rsplit_once('.').is_some_and(|(name, end)| {
            !name.is_empty() && end.len() >= 2 && end.bytes().all(|b| b.is_ascii_alphabetic())
        })
    })
}

fn ipv4(word: &str) -> bool {
    let parts: Vec<&str> = word.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
}

fn ipv6(word: &str) -> bool {
    word.matches(':').count() >= 2 && word.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
}

/// A key, token, password or other secret, by its known prefixes, its assignment, or its length and mix.
fn credential(word: &str) -> bool {
    const PREFIXES: [&str; 22] = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "sk-",
        "sk_",
        "pk_",
        "rk_",
        "xoxa-",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "akia",
        "asia",
        "aiza",
        "eyj",
        "hf_",
        "npm_",
        "shpat_",
    ];
    const NAMES: [&str; 9] = ["token", "key", "secret", "password", "passwd", "pwd", "auth", "bearer", "session"];
    if word.len() >= 12 && PREFIXES.iter().any(|p| word.starts_with(p)) {
        return true;
    }
    if let Some((name, value)) = word.split_once(['=', ':']) {
        if !value.is_empty() && NAMES.iter().any(|n| name.contains(n)) {
            return true;
        }
    }
    let hex = word.bytes().filter(u8::is_ascii_hexdigit).count();
    if hex >= 24 && word.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return true;
    }
    // A long run of letters mixed with digits is a key, not a word: `x86_64-linux-gnu` passes, `a1b2c3…` does not.
    word.split(['-', '.', '_']).any(|part| {
        part.len() >= 16 && part.bytes().any(|b| b.is_ascii_digit()) && part.bytes().any(|b| b.is_ascii_alphabetic())
    })
}

fn longest_digits(word: &str) -> usize {
    word.split(|c: char| !c.is_ascii_digit()).map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn scrubbing_removes_addresses_links_numbers_and_credentials() {
        for (given, kept) in [
            ("Mail ME at jane.doe@example.org now", "mail me at [email] now"),
            ("@someone's notion alternative", "[email] notion alternative"),
            ("see https://example.com/a?b=c and www.example.net", "see [url] and [url]"),
            ("docs at example.com/private/page", "docs at [url]"),
            ("from 203.0.113.7 or 2001:db8::1", "from [ip] or [ip]"),
            ("call +1 5551234567", "call +1 [number]"),
            ("ghp_ABCdef1234567890abcdef1234567890 leaked", "[token] leaked"),
            ("token=hunter2 password:swordfish", "[token] [token]"),
            ("key sk-live-abcdef123456", "key [token]"),
            ("id 550e8400-e29b-41d4-a716-446655440000", "id [token]"),
            ("jwt eyJhbGciOiJIUzI1NiJ9.e30.abc", "jwt [token]"),
            ("random a1b2c3d4e5f6g7h8i9j0k1", "random [token]"),
        ] {
            assert_eq!(scrub(given), kept, "{given}");
        }
    }

    #[test]
    fn scrubbing_keeps_ordinary_developer_words() {
        for kept in
            ["node.js self-hosted k8s monitoring", "x86_64-unknown-linux-gnu", "c++ orm", "owner/name", "yt-dlp 2fa"]
        {
            assert_eq!(scrub(kept), kept);
        }
        assert_eq!(scrub("Postman   ALTERNATIVE\n"), "postman alternative");
        assert_eq!(scrub(&"é".repeat(150)).chars().count(), 100);
        assert_eq!(scrub("a\u{7}b"), "ab");
    }

    #[test]
    fn a_plain_hit_is_counted_without_its_words() {
        let data = json!({"total": 3, "relaxed": false, "results": []});
        let event = discovery("discover", &query(&[("q", "jane@example.org rust")]), &data);
        assert_eq!(event, Event { outcome: "hit", endpoint: "discover", total: 3, ..Event::default() });
    }

    #[test]
    fn misses_keep_only_named_parameters_scrubbed() {
        // A parameter the service does not read, such as a forwarded address, is never recorded.
        let asked = query(&[
            ("q", "Notion alternative for me@example.org"),
            ("lang", "Rust"),
            ("topic", "Notes & PKM"),
            ("topic", "Office"),
            ("x-forwarded-for", "198.51.100.4"),
            ("cookie", "session=abc"),
        ]);
        let zero = discovery("discover", &asked, &json!({"total": 0, "relaxed": false}));
        assert_eq!(zero.outcome, "zero");
        assert_eq!(zero.q, "notion alternative for [email]");
        assert_eq!((zero.lang.as_str(), zero.topic.as_str(), zero.mode), ("rust", "notes & pkm | office", "intent"));
        let relaxed = json!({"total": 2, "relaxed": true, "results": [
            {"omitted": ["raspberry", "pi"]}, {"omitted": ["pi", "token=abc123"]}
        ]});
        let event = discovery("discover", &asked, &relaxed);
        assert_eq!((event.outcome, event.omitted.as_str()), ("relaxed", "raspberry pi [token]"));
        for blob in event.blobs().iter().chain(zero.blobs().iter()) {
            assert!(!blob.contains('@') && !blob.contains("198.51") && !blob.contains("session"), "{blob}");
        }
    }

    #[test]
    fn tool_searches_and_lookups_are_recorded_the_same_way() {
        let call = json!({"params": {"name": "search_repositories", "arguments": {"q": "postgress", "page": 2}}});
        let answer = json!({"result": {"isError": false, "structuredContent": {"total": 0, "relaxed": false}}});
        let event = tool(&call, &answer).unwrap();
        assert_eq!((event.endpoint, event.outcome, event.q.as_str()), ("mcp:search_repositories", "zero", "postgress"));
        assert!(tool(&json!({"params": {"name": "get_repository"}}), &answer).is_none());
        assert!(tool(&call, &json!({"result": {"isError": true}})).is_none());
        let found = search(&query(&[("q", "PDF reader")]), 0);
        assert_eq!((found.outcome, found.q.as_str(), found.mode), ("zero", "pdf reader", "literal"));
        assert!(search(&query(&[("q", "pdf")]), 4).q.is_empty());
        let lost = missing("repo", "Someone/Old-Name");
        assert_eq!((lost.outcome, lost.endpoint, lost.key.as_str()), ("not_found", "repo", "someone/old-name"));
    }
}
