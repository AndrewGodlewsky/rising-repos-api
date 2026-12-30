//! The catalogue in parts (#34). Before one `/catalogue.tsv` reaches Cloudflare Pages' 25 MiB limit on a file, the
//! site can publish it as several files and a manifest, `/catalogue/index.json`, that names them in order:
//!
//! ```json
//! {"format": 4, "parts": ["/catalogue/part-01.tsv", "/catalogue/part-02.tsv"]}
//! ```
//!
//! Each part is a whole catalogue in the manifest's format, 3 or 4, with both header lines, and a GitHub id is in at most one row of all of
//! them. The service reads the parts as one catalogue, so an established repository's age is still counted on the
//! newest board day of every part. While the site publishes no manifest, it answers 404, and the service reads
//! `/catalogue.tsv` as before.

use std::future::Future;

use crate::list::{header, List, ListError, CATALOGUE_V3, CATALOGUE_V4};

/// The site every part is read from: a manifest names paths on it, never an address of its own.
pub const SITE: &str = "https://risingrepos.com";

/// The manifest's address.
pub const MANIFEST_URL: &str = "https://risingrepos.com/catalogue/index.json";

/// The catalogue in one file, read while the site publishes no manifest.
pub const CATALOGUE_URL: &str = "https://risingrepos.com/catalogue.tsv";

/// The most parts a manifest may name. Each is one subrequest, and a Worker may make 50 in a request; 20 parts of
/// 25 MiB would also hold far more than the isolate's 128 MB could read.
pub const MAX_PARTS: usize = 20;

/// The longest manifest read. Twenty paths of the longest name take under 2 KB.
const MAX_MANIFEST: usize = 16 * 1024;

/// The longest part name, between `/catalogue/` and `.tsv`.
const MAX_NAME: usize = 64;

/// The paths of the parts the manifest in `text` names, in its order, or why it cannot be used. Keys besides `format`
/// and `parts` are ignored, so the site may add one without breaking the service.
pub fn manifest(text: &str) -> Result<Vec<String>, String> {
    if text.len() > MAX_MANIFEST {
        return Err(format!("the manifest is {} bytes, over {MAX_MANIFEST}", text.len()));
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| "the manifest is not JSON")?;
    let object = value.as_object().ok_or("the manifest is not a JSON object")?;
    // An integer only: 3.0 or "3" is refused.
    if !matches!(object.get("format").and_then(serde_json::Value::as_u64), Some(3 | 4)) {
        return Err("the manifest's format is not 3 or 4".into());
    }
    let parts = object.get("parts").and_then(serde_json::Value::as_array).ok_or("the manifest has no parts list")?;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(format!("the manifest names {} parts, and it may name 1 to {MAX_PARTS}", parts.len()));
    }
    let mut paths: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        let path = part.as_str().ok_or("a part is not a string")?;
        if !safe(path) {
            return Err(format!("the part {path:?} is not a file /catalogue/<letters, digits, - or _>.tsv"));
        }
        if paths.iter().any(|known| known == path) {
            return Err(format!("the part {path:?} is named twice"));
        }
        paths.push(path.to_string());
    }
    Ok(paths)
}

/// Whether `path` names a file directly under the site's `/catalogue/`, so that the address made from it can only be
/// the site's own: a name of ASCII letters, digits, hyphens and underscores leaves no room for `..`, a scheme, a host,
/// another folder, an escape, a query or a fragment.
fn safe(path: &str) -> bool {
    path.strip_prefix("/catalogue/").and_then(|rest| rest.strip_suffix(".tsv")).is_some_and(|name| {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
        !name.is_empty() && name.len() <= MAX_NAME && name.bytes().all(allowed)
    })
}

/// What the site gave as the catalogue.
#[derive(Debug, PartialEq)]
pub enum Fetched {
    /// One text, as `/catalogue.tsv` and `/repos.tsv` are.
    Whole(String),
    /// The parts the manifest named, in its order, and their texts.
    Parts(Vec<String>, Vec<String>),
    /// The manifest names the parts already held, so none was asked for.
    Unchanged,
}

/// Whether a part's name ends in the hash of its content, as `part-01-6eaac8cf.tsv` does: the site puts the first eight
/// hexadecimal digits of its SHA-256 there. Only such a name says that a part has not changed.
fn hashed(path: &str) -> bool {
    path.strip_suffix(".tsv").and_then(|name| name.rsplit_once('-')).is_some_and(|(_, hash)| {
        hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// Ask the site for the catalogue with `get`, which gives an address's text, nothing when the site answers 404, or
/// why it could not be read. The manifest is asked for first. When it is missing, `/catalogue.tsv` is read as before
/// the manifest existed; when it is there, every part it names is asked for at once, and any part that fails, or a
/// manifest that cannot be used, fails the whole fetch, so that the cache keeps the catalogue it holds.
///
/// `held` names the parts of the catalogue the cache holds. When the manifest names the same parts in the same order,
/// and each name carries its content's hash, no part is asked for (#41).
pub async fn fetch<F, R>(get: F, held: &[String]) -> Result<Fetched, String>
where
    F: Fn(String) -> R,
    R: Future<Output = Result<Option<String>, String>>,
{
    let Some(text) = get(MANIFEST_URL.to_string()).await.map_err(|error| format!("{MANIFEST_URL}: {error}"))? else {
        let whole = get(CATALOGUE_URL.to_string()).await.map_err(|error| format!("{CATALOGUE_URL}: {error}"))?;
        return whole.map(Fetched::Whole).ok_or_else(|| format!("{CATALOGUE_URL}: it answered 404"));
    };
    let paths = manifest(&text).map_err(|error| format!("{MANIFEST_URL}: {error}"))?;
    if paths == held && paths.iter().all(|path| hashed(path)) {
        return Ok(Fetched::Unchanged);
    }
    let parts = futures_util::future::try_join_all(paths.iter().map(|path| {
        let part = get(url(path));
        async move {
            let error = |what: String| format!("{path}: {what}");
            part.await.map_err(error)?.ok_or_else(|| error("it answered 404".into()))
        }
    }))
    .await?;
    Ok(Fetched::Parts(paths, parts))
}

/// The address of a path that `manifest` accepted.
pub fn url(path: &str) -> String {
    format!("{SITE}{path}")
}

/// Compare the parts against the validated catalogue without allocating another joined copy (#41). Each part
/// must have the same two header lines and end on a row boundary. Any other spelling goes through `read`.
pub fn unchanged(list: &List, parts: &[String]) -> bool {
    if !list.ids_checked || parts.is_empty() {
        return false;
    }
    let Some((end, _)) = list.text().match_indices('\n').nth(1) else { return false };
    let (opening, mut rest) = list.text().split_at(end + 1);
    for part in parts {
        let Some(body) = part.strip_prefix(opening) else { return false };
        let Some(after) = rest.strip_prefix(body) else { return false };
        rest = if body.is_empty() || body.ends_with('\n') {
            after
        } else if let Some(next) = after.strip_prefix('\n') {
            next
        } else {
            return false;
        };
    }
    rest.is_empty()
}

/// The catalogue in `parts`, in the manifest's order, read as one, in the format the first part says. A part that is not
/// a whole catalogue in that format, a row any part could not be read in, and a GitHub id in two rows refuse the whole
/// catalogue.
///
/// The rows are copied into one text, as the list keeps places in one text. Each part is let go once copied, so the
/// parts and the text together never hold more than the parts did and the largest part again.
pub fn read(parts: Vec<String>) -> Result<List, ListError> {
    // Format 3 is what the site published before rising-repos-site#659, and is what a part in no known format is
    // held to, so that it is refused on its first line.
    let newer = parts.first().and_then(|part| part.lines().next()) == Some(CATALOGUE_V4);
    let opening = if newer { [CATALOGUE_V4.to_string(), header(4)] } else { [CATALOGUE_V3.to_string(), header(3)] };
    let first = format!("{}\n{}\n", opening[0], opening[1]);
    let mut rows = Vec::with_capacity(parts.len());
    for (at, part) in parts.iter().enumerate() {
        rows.push(rows_of(part, &opening).map_err(|(line, what)| ListError { part: Some(at + 1), line, what })?);
    }
    let size = first.len() + parts.iter().zip(&rows).map(|(part, from)| part.len() - from + 1).sum::<usize>();
    let mut text = String::with_capacity(size);
    text.push_str(&first);
    // The line of the joined text that each part's first row is on, counted from 1.
    let mut starts = Vec::with_capacity(parts.len());
    let mut line = 3;
    for (part, from) in parts.into_iter().zip(rows) {
        starts.push(line);
        let body = &part[from..];
        text.push_str(body);
        if !body.is_empty() && !body.ends_with('\n') {
            text.push('\n');
        }
        line += body.matches('\n').count() + usize::from(!body.is_empty() && !body.ends_with('\n'));
    }
    List::parse_unique(text).map_err(|error| {
        // Every line of the joined text past its two header lines is in a part: say which, and where in it.
        match starts.iter().rposition(|start| *start <= error.line) {
            Some(at) => ListError { part: Some(at + 1), line: error.line - starts[at] + 3, what: error.what },
            None => error,
        }
    })
}

/// Where the rows of `part` begin, after its two header lines, or the line, counted from 1, that is not the one
/// `opening` gives.
fn rows_of(part: &str, opening: &[String; 2]) -> Result<usize, (usize, String)> {
    let mut from = 0;
    for (line, expected) in opening.iter().enumerate().map(|(at, expected)| (at + 1, expected)) {
        let end = part[from..].find('\n').map(|at| from + at);
        let found = &part[from..end.unwrap_or(part.len())];
        if found.strip_suffix('\r').unwrap_or(found) != expected {
            let what =
                if line == 1 { format!("the part does not say {expected:?}") } else { "unexpected field names".into() };
            return Err((line, what));
        }
        from = end.map_or(part.len(), |at| at + 1);
    }
    Ok(from)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::task::{Context, Poll, Waker};

    /// A row on a board, last seen on `day` at `rank`.
    pub fn board(name: &str, id: u64, day: &str, rank: u32) -> String {
        let row = format!(
            "{name}\tRust\t900\t{day}\t{rank}\t2026-11-01:9,{day}:{rank}\tA tool.\t{id}\tA headline\t[]\tMIT\t2026-11-25T10:00:00Z\t1\t1\tDoes things.\t2024-01-01T00:00:00Z\t100–1k\tboard\t0\tEnglish\tcli\t[]\t[]\t[]\tReads a file.\n"
        );
        assert_eq!(row.split('\t').count(), 25);
        row
    }

    /// A row never on a board, created at `created`.
    pub fn established(name: &str, id: u64, stars: u64, created: &str) -> String {
        let row = format!(
            "{name}\tGo\t{stars}\t\t\t\tA staple.\t{id}\t\t[]\t\t\t\t\t\t{created}\t10k+\testablished\t\t\t\t\t\t\t\n"
        );
        assert_eq!(row.split('\t').count(), 25);
        row
    }

    /// A whole format 3 catalogue of `rows`, as each part is.
    pub fn part(rows: &[String]) -> String {
        format!("{CATALOGUE_V3}\n{}\n{}", header(3), rows.concat())
    }

    fn parts() -> Vec<String> {
        vec![
            // The established row's part has only an older board day: its age is counted on the newest of every part.
            part(&[established("e/old", 10, 40_000, "2025-11-26T00:00:00Z"), board("a/earlier", 1, "2026-11-20", 1)]),
            part(&[board("b/newest", 2, "2026-11-26", 7), established("e/bigger", 11, 90_000, "2026-11-25T23:00:00Z")]),
            part(&[board("c/top", 3, "2026-11-26", 2)]),
        ]
    }

    fn names(list: &List) -> Vec<&str> {
        list.repos().map(|repo| repo.full_name).collect()
    }

    #[test]
    fn parts_are_read_as_one_catalogue_in_its_own_order() {
        let list = read(parts()).unwrap();
        assert_eq!(list.format, 3);
        assert_eq!(
            names(&list),
            ["c/top", "b/newest", "a/earlier", "e/bigger", "e/old"],
            "newest board day and best rank first across parts, then established ones by stars"
        );
        let mut whole = parts()[0].clone();
        for later in &parts()[1..] {
            whole.extend(later.lines().skip(2).map(|line| format!("{line}\n")));
        }
        let one = List::parse(whole).unwrap();
        assert!(list.repos().eq(one.repos()), "the parts read exactly as the one file they were cut from");
        assert_eq!(list.oldest_of_newest_days(3), Some("2026-11-01"));
    }

    /// `part`, a format 3 catalogue, as format 4 writes it, with each row's new columns empty.
    fn newer(part: &str) -> String {
        let rows: String = part.lines().skip(2).map(|row| format!("{row}{}\n", "\t".repeat(12))).collect();
        format!("{CATALOGUE_V4}\n{}\n{rows}", header(4))
    }

    #[test]
    fn parts_in_format_4_are_read_as_one_and_never_beside_parts_in_format_3() {
        let four: Vec<String> = parts().iter().map(|part| newer(part)).collect();
        let list = read(four.clone()).unwrap();
        assert_eq!(list.format, 4);
        assert_eq!(names(&list), names(&read(parts()).unwrap()));
        let mixed = |first: &str, second: &str| {
            let error = read(vec![first.into(), second.into()]).err().unwrap();
            (error.part, error.line)
        };
        assert_eq!(mixed(&four[0], &parts()[1]), (Some(2), 1));
        assert_eq!(mixed(&parts()[0], &four[1]), (Some(2), 1));
        assert_eq!(manifest(r#"{"format":4,"parts":["/catalogue/part-01.tsv"]}"#).unwrap(), ["/catalogue/part-01.tsv"]);
    }

    #[test]
    fn an_established_age_counts_on_the_newest_board_day_of_every_part() {
        let list = read(parts()).unwrap();
        let age = |name: &str| list.repos().find(|r| r.full_name == name).unwrap().detail.unwrap().age_days;
        // 26 November 2025 to 26 November 2026, the newest day, in the second and third parts, not 20 November.
        assert_eq!(age("e/old"), Some(365));
        assert_eq!(age("e/bigger"), Some(1));
        // A part on its own knows only its own days.
        let alone = read(parts()[..1].to_vec()).unwrap();
        assert_eq!(alone.repos().find(|r| r.full_name == "e/old").unwrap().detail.unwrap().age_days, Some(359));
    }

    #[test]
    fn a_part_may_end_without_a_newline_have_no_rows_or_use_crlf() {
        let mut odd = parts();
        odd[0] = odd[0].replace('\n', "\r\n");
        odd[1].pop();
        odd.insert(2, part(&[]));
        // Compared by what each row says, since a carriage return moves where the text is.
        let said = |list: List| {
            list.repos()
                .map(|r| {
                    let age = r.detail.unwrap().age_days;
                    format!("{} {} {} {} {:?} {age:?}", r.full_name, r.headline, r.summary, r.how, r.history)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(said(read(odd).unwrap()), said(read(parts()).unwrap()));
    }

    #[test]
    fn a_github_id_in_two_rows_refuses_the_catalogue() {
        let mut two = parts();
        two[2] = part(&[board("c/top", 3, "2026-11-26", 2), board("a/renamed", 1, "2026-11-26", 3)]);
        let error = read(two).err().unwrap();
        assert_eq!((error.part, error.line), (Some(3), 4), "{error}");
        assert_eq!(error.to_string(), "part 3, line 4: GitHub id 1 is on an earlier line");
        let within = vec![part(&[board("a/one", 1, "2026-11-26", 2), established("a/two", 1, 20_000, "")])];
        assert_eq!(read(within).err().unwrap().line, 4);
        // One file read as before keeps today's reading, which never asked for this.
        let whole = part(&[board("a/one", 1, "2026-11-26", 2), board("a/two", 1, "2026-11-26", 3)]);
        assert!(List::parse(whole.clone()).is_ok());
        assert!(List::parse_unique(whole).is_err());
    }

    #[test]
    fn a_malformed_part_refuses_the_catalogue_and_says_where() {
        let with = |at: usize, text: String| {
            let mut parts = parts();
            parts[at] = text;
            let error = read(parts).err().expect("refused");
            (error.part, error.line)
        };
        let rows = || parts()[1].lines().skip(2).map(|l| format!("{l}\n")).collect::<String>();
        assert_eq!(with(1, parts()[1].replacen("format 3", "format 2", 1)), (Some(2), 1));
        assert_eq!(with(1, String::new()), (Some(2), 1));
        assert_eq!(with(1, rows()), (Some(2), 1), "a part without its header lines");
        assert_eq!(with(1, parts()[1].replacen("\tkind\tplatforms", "\tplatforms\tkind", 1)), (Some(2), 2));
        assert_eq!(with(2, format!("{}{}", parts()[2], "x/short\tRust\t5\n")), (Some(3), 4));
        assert_eq!(with(1, parts()[1].replacen("\tboard\t", "\trising\t", 1)), (Some(2), 3));
        assert_eq!(with(0, parts()[0].replacen("2026-11-20\t1", "2026-11-20\tfirst", 1)), (Some(1), 4));
        assert_eq!(with(1, format!("{}\n", parts()[1])), (Some(2), 5), "a blank line");
    }

    /// The answer of a future that is ready at once, as every answer of the fake site below is.
    fn now<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the fake site answers at once"),
        }
    }

    /// Fetch the catalogue from a site that answers `pages`, and 404 for any other address, returning what was fetched
    /// and every address asked for.
    fn fetch_from(pages: &[(&str, Result<&str, &str>)]) -> (Result<Fetched, String>, Vec<String>) {
        fetch_holding(pages, &[])
    }

    /// As `fetch_from`, for a cache that holds the parts named in `held`.
    fn fetch_holding(pages: &[(&str, Result<&str, &str>)], held: &[&str]) -> (Result<Fetched, String>, Vec<String>) {
        let held: Vec<String> = held.iter().map(|name| name.to_string()).collect();
        let pages: HashMap<String, Result<String, String>> = pages
            .iter()
            .map(|(url, page)| (url.to_string(), page.map(str::to_string).map_err(str::to_string)))
            .collect();
        let asked = RefCell::new(Vec::new());
        let got = now(fetch(|url: String| {
            asked.borrow_mut().push(url.clone());
            std::future::ready(pages.get(&url).cloned().map_or(Ok(None), |page| page.map(Some)))
        }, &held));
        (got, asked.into_inner())
    }

    const ONE: &str = "https://risingrepos.com/catalogue/part-01.tsv";
    const TWO: &str = "https://risingrepos.com/catalogue/part-02.tsv";
    const BOTH: &str = r#"{"format":3,"parts":["/catalogue/part-01.tsv","/catalogue/part-02.tsv"]}"#;

    #[test]
    fn without_a_manifest_the_one_file_is_read_as_before() {
        let whole = part(&[board("a/one", 1, "2026-11-26", 1)]);
        let (got, asked) = fetch_from(&[(CATALOGUE_URL, Ok(&whole))]);
        assert_eq!(got, Ok(Fetched::Whole(whole)));
        assert_eq!(asked, [MANIFEST_URL, CATALOGUE_URL]);
        let (got, asked) = fetch_from(&[]);
        assert!(got.is_err(), "neither published");
        assert_eq!(asked, [MANIFEST_URL, CATALOGUE_URL]);
    }

    #[test]
    fn with_a_manifest_every_part_is_fetched_in_its_order_and_the_one_file_never() {
        let (one, two) = (part(&[board("a/one", 1, "2026-11-26", 1)]), part(&[board("b/two", 2, "2026-11-26", 2)]));
        let site =
            [(MANIFEST_URL, Ok(BOTH)), (ONE, Ok(one.as_str())), (TWO, Ok(two.as_str())), (CATALOGUE_URL, Ok("old"))];
        let (got, asked) = fetch_from(&site);
        assert_eq!(got, Ok(Fetched::Parts(
            vec!["/catalogue/part-01.tsv".into(), "/catalogue/part-02.tsv".into()],
            vec![one.clone(), two.clone()],
        )));
        assert_eq!(asked, [MANIFEST_URL, ONE, TWO]);
    }

    #[test]
    fn parts_are_skipped_only_when_the_manifest_names_the_same_content_in_the_same_order() {
        let (a, b, c) = ("/catalogue/part-01-0a1b2c3d.tsv", "/catalogue/part-02-99887766.tsv", "/catalogue/part-02-99887767.tsv");
        let manifest = |parts: &[&str]| serde_json::json!({"format": 4, "parts": parts}).to_string();
        let asked = |named: &[&str], held: &[&str]| {
            let (text, urls) = (manifest(named), [a, b, c].map(url));
            let mut site: Vec<(&str, Result<&str, &str>)> = urls.iter().map(|url| (url.as_str(), Ok("x"))).collect();
            site.push((MANIFEST_URL, Ok(&text)));
            let (got, asked) = fetch_holding(&site, held);
            (got.unwrap() == Fetched::Unchanged, asked.len())
        };
        assert_eq!(asked(&[a, b], &[a, b]), (true, 1), "only the manifest is asked for");
        assert_eq!(asked(&[a, c], &[a, b]), (false, 3), "one part changed");
        assert_eq!(asked(&[b, a], &[a, b]), (false, 3), "another order");
        assert_eq!(asked(&[a], &[a, b]), (false, 2), "a part was dropped");
        assert_eq!(asked(&[a, b], &[a]), (false, 3), "a part was added");
        assert_eq!(asked(&[a, b], &[]), (false, 3), "nothing is held");
        // A name without a hash can hold new content, so its part is read every time.
        let site = [(MANIFEST_URL, Ok(BOTH)), (ONE, Ok("x")), (TWO, Ok("y"))];
        let (got, asked) = fetch_holding(&site, &["/catalogue/part-01.tsv", "/catalogue/part-02.tsv"]);
        assert_ne!(got, Ok(Fetched::Unchanged));
        assert_eq!(asked.len(), 3);
    }

    #[test]
    fn a_name_carries_a_hash_only_as_the_site_writes_one() {
        assert!(hashed("/catalogue/part-01-6eaac8cf.tsv"));
        for name in ["part-01", "part-01-6eaac8c", "part-01-6eaac8cff", "part-01-6EAAC8CF", "part-01-6eaac8cg", "6eaac8cf"] {
            assert!(!hashed(&format!("/catalogue/{name}.tsv")), "{name}");
        }
    }

    #[test]
    fn only_a_404_falls_back_and_any_failed_part_fails_the_fetch() {
        let one = part(&[board("a/one", 1, "2026-11-26", 1)]);
        let old = part(&[board("z/old", 9, "2026-11-26", 1)]);
        for (site, why) in [
            (vec![(MANIFEST_URL, Err("answered 503")), (CATALOGUE_URL, Ok(old.as_str()))], "the manifest failed"),
            (vec![(MANIFEST_URL, Ok("<html>")), (CATALOGUE_URL, Ok(old.as_str()))], "the manifest is not JSON"),
            (vec![(MANIFEST_URL, Ok(BOTH)), (ONE, Ok(&one)), (CATALOGUE_URL, Ok(&old))], "a part is 404"),
            (vec![(MANIFEST_URL, Ok(BOTH)), (ONE, Ok(one.as_str())), (TWO, Err("answered 500"))], "a part failed"),
        ] {
            let (got, asked) = fetch_from(&site);
            assert!(got.is_err(), "{why}");
            assert!(!asked.iter().any(|url| url == CATALOGUE_URL), "{why}: no fallback but on 404");
        }
    }

    #[test]
    fn a_part_off_the_site_is_never_asked_for() {
        let manifest = r#"{"format":3,"parts":["/catalogue/part-01.tsv","https://evil.example/catalogue/x.tsv"]}"#;
        let (got, asked) = fetch_from(&[(MANIFEST_URL, Ok(manifest)), (ONE, Ok("x"))]);
        assert!(got.is_err());
        assert_eq!(asked, [MANIFEST_URL], "no part is fetched when any is refused");
    }

    #[test]
    fn a_manifest_names_its_parts_in_order() {
        let text = r#"{"format": 3, "parts": ["/catalogue/part-02.tsv", "/catalogue/part-01.tsv"], "rows": 9}"#;
        assert_eq!(manifest(text).unwrap(), ["/catalogue/part-02.tsv", "/catalogue/part-01.tsv"]);
        assert_eq!(url("/catalogue/part-02.tsv"), "https://risingrepos.com/catalogue/part-02.tsv");
        let twenty: Vec<String> = (1..=MAX_PARTS).map(|n| format!("\"/catalogue/part_{n:02}.tsv\"")).collect();
        let text = format!(r#"{{"format":3,"parts":[{}]}}"#, twenty.join(","));
        assert_eq!(manifest(&text).unwrap().len(), MAX_PARTS);
    }

    #[test]
    fn a_manifest_outside_its_contract_is_refused() {
        let with = |parts: &str| format!(r#"{{"format":3,"parts":{parts}}}"#);
        let many: Vec<String> = (1..=MAX_PARTS + 1).map(|n| format!("\"/catalogue/part-{n:02}.tsv\"")).collect();
        for (text, why) in [
            ("".to_string(), "empty"),
            ("<!doctype html><title>Not found</title>".to_string(), "a page, not JSON"),
            (r#"["/catalogue/part-01.tsv"]"#.to_string(), "not an object"),
            (r#"{"parts":["/catalogue/part-01.tsv"]}"#.to_string(), "no format"),
            (r#"{"format":2,"parts":["/catalogue/part-01.tsv"]}"#.to_string(), "format 2"),
            (r#"{"format":5,"parts":["/catalogue/part-01.tsv"]}"#.to_string(), "format 5"),
            (r#"{"format":"3","parts":["/catalogue/part-01.tsv"]}"#.to_string(), "format as text"),
            (r#"{"format":3.0,"parts":["/catalogue/part-01.tsv"]}"#.to_string(), "format as a float"),
            (r#"{"format":3}"#.to_string(), "no parts"),
            (with("[]"), "empty parts"),
            (with(r#""/catalogue/part-01.tsv""#), "parts not a list"),
            (with(&format!("[{}]", many.join(","))), "too many parts"),
            (with(r#"["/catalogue/part-01.tsv",1]"#), "a part not a string"),
            (with(r#"["/catalogue/part-01.tsv","/catalogue/part-01.tsv"]"#), "a part named twice"),
            (format!("{:width$}", with(r#"["/catalogue/part-01.tsv"]"#), width = MAX_MANIFEST + 1), "too long"),
        ] {
            assert!(manifest(&text).is_err(), "{why}");
        }
    }

    #[test]
    fn a_part_off_the_site_or_outside_the_catalogue_folder_is_refused() {
        for path in [
            "https://evil.example/catalogue/part-01.tsv",
            "//evil.example/catalogue/part-01.tsv",
            "http://risingrepos.com/catalogue/part-01.tsv",
            "catalogue/part-01.tsv",
            "/catalogue/../repos.tsv",
            "/catalogue/..%2Fapi.tsv",
            "/catalogue/sub/part-01.tsv",
            "/catalogue/part-01.tsv?x=1",
            "/catalogue/part-01.tsv#top",
            "/catalogue/part-01.tsv/",
            "/catalogue/part-01.TSV",
            "/catalogue/part-01.json",
            "/catalogue/.tsv",
            "/catalogue/part.01.tsv",
            "/catalogue/part 01.tsv",
            "/catalogue/part\\01.tsv",
            "/catalogue/pärt-01.tsv",
            "/Catalogue/part-01.tsv",
            "/repos.tsv",
            "/catalogue.tsv",
            &format!("/catalogue/{}.tsv", "a".repeat(MAX_NAME + 1)),
        ] {
            let text = serde_json::json!({"format": 3, "parts": ["/catalogue/part-01.tsv", path]}).to_string();
            assert!(manifest(&text).is_err(), "{path}");
        }
        let longest = format!("/catalogue/{}.tsv", "a".repeat(MAX_NAME));
        assert!(manifest(&serde_json::json!({"format": 3, "parts": [longest]}).to_string()).is_ok());
    }
}
