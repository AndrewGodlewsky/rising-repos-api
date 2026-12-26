//! Which address a request asks for, and what its query says.

use crate::card::{Style, Theme};

/// The most characters of `q` that a search reads (rising-repos-site#173).
pub const QUERY_LIMIT: usize = 100;

/// The most words of `q` that a search reads. Each word is looked for in every repository, so many short words would
/// multiply a search's CPU, which Workers Paid bills past what each month includes, and which the Workers Free plan
/// held to 10 ms (the final review of rising-repos-api#1).
pub const WORD_LIMIT: usize = 8;

#[derive(Debug, PartialEq)]
pub struct SearchQuery {
    /// The words of `q`, lowercased. A piece with no letter or digit in it is not a word.
    pub words: Vec<String>,
    /// The words of `q` past the first `WORD_LIMIT`, which the search does not read, so that the answer can say so
    /// rather than leave them out without a word (#3).
    pub left_out: Vec<String>,
    pub lang: Option<String>,
    /// The newest this many board days, when it is a number above 0.
    pub since: Option<usize>,
    /// The page asked for, counted from 1.
    pub page: usize,
    pub json: bool,
}

#[derive(Debug, PartialEq)]
pub enum Route {
    Search(SearchQuery),
    Repo { owner: String, name: String, json: bool },
    /// A repository's README card (rising-repos-site#333).
    Badge { owner: String, name: String, style: Style, theme: Theme, show_rank: bool },
    /// The link under a README's card, to the board day of the repository's best rank (rising-repos-site#333).
    Go { owner: String, name: String },
    NotFound,
}

/// The address a request names, read from its path and its query. Only `/api/search`, `/api/repo/<owner>/<name>`,
/// `/api/badge/<owner>/<name>`, and `/api/go/<owner>/<name>` exist; every other path is `NotFound`. A key given
/// twice is read where it first appears.
pub fn route(path: &str, query: &[(String, String)]) -> Route {
    let value = |key: &str| query.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_str());
    let json = value("format") == Some("json");
    if path == "/api/search" {
        let (words, left_out) = words(value("q").unwrap_or(""));
        return Route::Search(SearchQuery {
            words,
            left_out,
            lang: value("lang").filter(|lang| !lang.is_empty()).map(str::to_string),
            since: value("since").and_then(above_0),
            page: value("page").and_then(above_0).unwrap_or(1),
            json,
        });
    }
    if let Some((owner, name)) = path.strip_prefix("/api/repo/").and_then(owner_and_name) {
        return Route::Repo { owner, name, json };
    }
    if let Some((owner, name)) = path.strip_prefix("/api/badge/").and_then(owner_and_name) {
        // A README pasted before there was a choice keeps its best rank (#4, rising-repos-site#333).
        let style = match value("style") {
            Some("switchback") => Style::Switchback,
            Some("plain") => Style::Plain,
            _ => Style::Summit,
        };
        // Any other theme, or none, is the light card, which every README pasted before there was a dark one names
        // (rising-repos-site#502).
        let theme = if value("theme") == Some("dark") { Theme::Dark } else { Theme::Light };
        return Route::Badge { owner, name, style, theme, show_rank: value("rank") != Some("hide") };
    }
    if let Some((owner, name)) = path.strip_prefix("/api/go/").and_then(owner_and_name) {
        return Route::Go { owner, name };
    }
    Route::NotFound
}

/// The owner and the name of what follows an address's prefix: exactly two parts, neither empty.
fn owner_and_name(rest: &str) -> Option<(String, String)> {
    match rest.split('/').collect::<Vec<_>>().as_slice() {
        [owner, name] if !owner.is_empty() && !name.is_empty() => Some((owner.to_string(), name.to_string())),
        _ => None,
    }
}

/// The words of a query cut to `QUERY_LIMIT` characters: its pieces between white space, lowercased, leaving out a
/// piece with no letter or digit, so that a query of spaces or punctuation has no word to match. A word is read once,
/// and no more than `WORD_LIMIT` of them. The words after those, each once, come second: the search leaves them out,
/// and its answer names them (#3).
fn words(q: &str) -> (Vec<String>, Vec<String>) {
    let cut: String = q.chars().take(QUERY_LIMIT).collect();
    let mut words: Vec<String> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for word in cut.split_whitespace().filter(|piece| piece.chars().any(char::is_alphanumeric)).map(crate::list::lowercase) {
        if words.contains(&word) || left_out.contains(&word) {
            continue;
        }
        if words.len() < WORD_LIMIT {
            words.push(word);
        } else {
            left_out.push(word);
        }
    }
    (words, left_out)
}

fn above_0(text: &str) -> Option<usize> {
    text.parse::<usize>().ok().filter(|number| *number > 0)
}

/// What every answer sends but those of `indexed` addresses: search engines are asked to leave it out of their
/// indexes. The service answers an unbounded number of addresses, every combination of filters and every repository
/// at more than one address and format, and Google counts such a space against the whole site (#36). Fetching stays
/// open, so a visiting agent reads it as before: robots.txt does not shut it, since agents that fetch for a person
/// honour that file.
pub const NOINDEX: &str = "noindex";

/// Whether search engines may index the answer at `path`, the request's whole path: only the service's index and its
/// OpenAPI document, which describe it, and are one address each (#36).
pub fn indexed(path: &str) -> bool {
    matches!(path, "/api" | "/api/" | "/api/openapi.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(given: &[(&str, &str)]) -> Vec<(String, String)> {
        given.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
    }

    fn search(given: &[(&str, &str)]) -> SearchQuery {
        match route("/api/search", &pairs(given)) {
            Route::Search(query) => query,
            other => panic!("expected a search, got {other:?}"),
        }
    }

    #[test]
    fn search_path_parses_words_lang_since_page_and_format() {
        let given = [("q", "PDF  Reader"), ("lang", "Rust"), ("since", "7"), ("page", "2"), ("format", "json")];
        assert_eq!(
            search(&given),
            SearchQuery {
                words: vec!["pdf".into(), "reader".into()],
                left_out: vec![],
                lang: Some("Rust".into()),
                since: Some(7),
                page: 2,
                json: true,
            }
        );
        assert_eq!(
            search(&[("q", "pdf")]),
            SearchQuery { words: vec!["pdf".into()], left_out: vec![], lang: None, since: None, page: 1, json: false }
        );
    }

    #[test]
    fn query_is_cut_to_100_characters() {
        let long = "é".repeat(150);
        assert_eq!(search(&[("q", &long)]).words, vec!["é".repeat(100)]);
    }

    #[test]
    fn a_query_of_spaces_or_punctuation_has_no_words() {
        assert!(search(&[("q", "   ")]).words.is_empty());
        assert!(search(&[("q", "!!! -- ...")]).words.is_empty());
        assert_eq!(search(&[("q", "c++ node.js !!")]).words, vec!["c++", "node.js"]);
    }

    #[test]
    fn a_word_given_twice_is_read_once() {
        assert_eq!(search(&[("q", "pdf PDF reader pdf")]).words, vec!["pdf", "reader"]);
    }

    #[test]
    fn a_query_reads_at_most_8_words() {
        let words = search(&[("q", "one two three four five six seven eight nine ten")]).words;
        assert_eq!(words, vec!["one", "two", "three", "four", "five", "six", "seven", "eight"]);
    }

    #[test]
    fn the_words_past_the_eighth_are_kept_as_left_out_each_once() {
        let asked = search(&[("q", "a b c d e f g h pdf A parser pdf")]);
        assert_eq!(asked.words, vec!["a", "b", "c", "d", "e", "f", "g", "h"]);
        assert_eq!(asked.left_out, vec!["pdf", "parser"]);
        assert!(search(&[("q", "pdf reader")]).left_out.is_empty());
    }

    #[test]
    fn a_page_that_is_not_a_number_above_0_is_page_1() {
        for page in ["0", "-3", "two", ""] {
            assert_eq!(search(&[("q", "pdf"), ("page", page)]).page, 1, "page={page}");
        }
    }

    #[test]
    fn repo_path_gives_owner_and_name() {
        assert_eq!(
            route("/api/repo/pallets/flask", &[]),
            Route::Repo { owner: "pallets".into(), name: "flask".into(), json: false }
        );
        assert_eq!(
            route("/api/repo/pallets/flask", &pairs(&[("format", "json")])),
            Route::Repo { owner: "pallets".into(), name: "flask".into(), json: true }
        );
    }

    #[test]
    fn badge_and_go_paths_give_owner_and_name() {
        assert_eq!(
            route("/api/badge/pallets/flask", &[]),
            Route::Badge {
                owner: "pallets".into(),
                name: "flask".into(),
                style: Style::Summit,
                theme: Theme::Light,
                show_rank: true
            }
        );
        assert_eq!(route("/api/go/vercel/next.js", &[]), Route::Go { owner: "vercel".into(), name: "next.js".into() });
    }

    #[test]
    fn only_the_badge_reads_the_style_and_rank_choices() {
        let badge = |query: &[(&str, &str)]| route("/api/badge/a/b", &pairs(query));
        let options = [("style", "switchback"), ("rank", "hide")];
        let expected = |style, show_rank| Route::Badge {
            owner: "a".into(),
            name: "b".into(),
            style,
            theme: Theme::Light,
            show_rank,
        };
        assert_eq!(badge(&options), expected(Style::Switchback, false));
        assert_eq!(badge(&[("style", "plain")]), expected(Style::Plain, true));
        assert_eq!(badge(&[("rank", "hide")]), expected(Style::Summit, false));
        assert_eq!(badge(&[]), badge(&[("style", "summit"), ("rank", "show")]));
        assert_eq!(badge(&[]), badge(&[("style", "<script>"), ("rank", "no")]));
        assert_eq!(badge(&options), badge(&[("style", "switchback"), ("style", "plain"), ("rank", "hide"), ("rank", "show")]));
        assert_eq!(route("/api/go/a/b", &pairs(&options)), route("/api/go/a/b", &[]));
    }

    #[test]
    fn only_theme_dark_asks_for_the_dark_card_beside_any_style_and_rank() {
        let theme = |query: &[(&str, &str)]| match route("/api/badge/a/b", &pairs(query)) {
            Route::Badge { theme, .. } => theme,
            other => panic!("expected a badge, got {other:?}"),
        };
        for style in ["summit", "switchback", "plain"] {
            for rank in ["show", "hide"] {
                assert_eq!(theme(&[("style", style), ("rank", rank), ("theme", "dark")]), Theme::Dark, "{style} {rank}");
                assert_eq!(theme(&[("style", style), ("rank", rank)]), Theme::Light, "{style} {rank}");
            }
        }
        for unknown in ["", "light", "Dark", "auto", "<script>"] {
            assert_eq!(theme(&[("theme", unknown)]), Theme::Light, "{unknown:?}");
        }
        assert_eq!(theme(&[("theme", "light"), ("theme", "dark")]), Theme::Light, "the first value counts");
        assert_eq!(route("/api/go/a/b", &pairs(&[("theme", "dark")])), route("/api/go/a/b", &[]));
    }

    #[test]
    fn badge_and_go_paths_need_exactly_an_owner_and_a_name() {
        for path in ["/api/badge", "/api/badge/", "/api/badge/a", "/api/badge/a/b/", "/api/badge//b", "/api/go/a", "/api/go/a/b/c"] {
            assert_eq!(route(path, &[]), Route::NotFound, "{path}");
        }
    }

    #[test]
    fn any_other_api_path_is_not_found() {
        for path in ["/api", "/api/", "/api/nothing", "/api/searchx", "/api/repo/pallets", "/api/repo/a/b/c", "/api/repo//flask"] {
            assert_eq!(route(path, &[]), Route::NotFound, "{path}");
        }
    }
}
