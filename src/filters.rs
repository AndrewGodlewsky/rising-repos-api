//! Counts for each choice in Search, across the whole result before paging (#22).
use crate::discovery::{param, Query};
use crate::list::{List, Repo};
use serde_json::{json, Value};
use std::collections::BTreeMap;

// Count UTC calendar days, including leap days. An absent or impossible date gives no age.
fn ordinal(date: &str) -> Option<u32> {
    let (year, rest) = date.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let year = year.parse::<u32>().ok().filter(|y| (1..=9999).contains(y))?;
    let month = month.parse::<usize>().ok()?.checked_sub(1)?;
    let day = day.parse::<u32>().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let lengths = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day == 0 || day > *lengths.get(month)? {
        return None;
    }
    let y = year - 1;
    Some(365 * y + y / 4 - y / 100 + y / 400 + lengths[..month].iter().sum::<u32>() + day)
}

pub fn age_days(created: &str, board: &str) -> Option<u32> {
    let (day, time) = created.split_once('T')?;
    if !time.ends_with('Z') && !time.ends_with("+00:00") {
        return None;
    }
    ordinal(board)?.checked_sub(ordinal(day)?)
}

pub const AGES: [&str; 4] = ["90d", "1y", "older", "unknown"];
pub const BEST: [u32; 3] = [10, 50, 100];
pub const APPEARANCES: [usize; 3] = [2, 5, 10];
const WINDOWS: [usize; 3] = [7, 30, 90];
const KEYS: [&str; 7] = ["lang", "since", "band", "license", "age", "best", "appearances"];

// Each replacement can have a different closest text match. A full match in one language must
// not hide a partial match that would be the best available in another language.
#[derive(Default)]
struct Tally {
    missed: usize,
    count: usize,
}

impl Tally {
    fn add(&mut self, missed: usize) {
        if self.count == 0 || missed < self.missed {
            self.missed = missed;
            self.count = 1;
        } else if missed == self.missed {
            self.count += 1;
        }
    }
}

pub struct Filters<'a> {
    lang: &'a str,
    since: Option<&'a str>,
    band: &'a str,
    license: &'a str,
    age: &'a str,
    best: Option<u32>,
    appearances: Option<usize>,
    windows: [Option<&'a str>; 3],
    dated: bool,
    counts: [BTreeMap<&'a str, Tally>; KEYS.len()],
    pub counting: bool,
}

pub struct Choices<'a> {
    repo: Repo<'a>,
    band: &'a str,
    license: &'a str,
    age: &'static str,
    failed: Option<&'static str>,
}

impl<'a> Filters<'a> {
    pub fn new(list: &'a List, query: &'a Query, since: Option<&'a str>) -> Option<Self> {
        let counting = param(query, "facets") == "1";
        if !counting && !query.iter().any(|(key, _)| KEYS[2..].contains(&key.as_str())) {
            return None;
        }
        Some(Self {
            lang: param(query, "lang"),
            since,
            band: param(query, "band"),
            license: param(query, "license"),
            age: param(query, "age"),
            best: param(query, "best").parse().ok(),
            appearances: param(query, "appearances").parse().ok(),
            windows: WINDOWS.map(|n| list.oldest_of_newest_days(n)),
            dated: list.dated,
            counts: Default::default(),
            counting,
        })
    }

    // A row missing two constraints cannot contribute even if the reader replaces one of them.
    pub fn choices(&self, repo: Repo<'a>) -> Option<Choices<'a>> {
        let detail = repo.detail?;
        let band = if detail.star_band.is_empty() { "unknown" } else { &detail.star_band };
        let license = if detail.license.is_empty() { "unknown" } else { &detail.license };
        let age = match detail.age_days {
            Some(0..=90) => AGES[0],
            Some(91..=365) => AGES[1],
            Some(_) => AGES[2],
            None => AGES[3],
        };
        let constraints = [
            ("lang", self.lang.is_empty() || crate::search::same_language(self.lang, repo.language)),
            ("since", self.since.is_none_or(|day| repo.last_board_day >= day)),
            ("band", self.band.is_empty() || self.dated && self.band == band),
            ("license", self.license.is_empty() || self.license == license),
            ("age", self.age.is_empty() || self.dated && self.age == age),
            ("best", self.best.is_none_or(|n| repo.best_rank <= n)),
            ("appearances", self.appearances.is_none_or(|n| repo.appearances >= n)),
        ];
        let mut failed = None;
        for (name, matches) in constraints {
            if !matches && (!self.counting || failed.replace(name).is_some()) {
                return None;
            }
        }
        Some(Choices { repo, band, license, age, failed })
    }

    /// Count the choices this row would satisfy. Only a row satisfying every current constraint is a hit.
    pub fn retain(&mut self, row: Choices<'a>, missed: usize) -> bool {
        if self.counting {
            for (name, choices) in KEYS.into_iter().zip(&mut self.counts) {
                if row.failed.is_some_and(|wrong| wrong != name) || (!self.dated && matches!(name, "band" | "age")) {
                    continue;
                }
                let mut add = |key| choices.entry(key).or_default().add(missed);
                add("");
                match name {
                    "lang" if !row.repo.language.is_empty() => add(row.repo.language),
                    "license" => add(row.license),
                    "band" => add(row.band),
                    "age" => add(row.age),
                    "since" => {
                        for (key, day) in ["7", "30", "90"].into_iter().zip(self.windows) {
                            if day.is_none_or(|d| row.repo.last_board_day >= d) {
                                add(key);
                            }
                        }
                    }
                    "best" => {
                        for (key, n) in ["10", "50", "100"].into_iter().zip(BEST) {
                            if row.repo.best_rank <= n {
                                add(key);
                            }
                        }
                    }
                    "appearances" => {
                        for (key, n) in ["2", "5", "10"].into_iter().zip(APPEARANCES) {
                            if row.repo.appearances >= n {
                                add(key);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        row.failed.is_none()
    }

    pub fn totals(self) -> Value {
        let mut answer = json!({});
        for (name, counts) in KEYS.into_iter().zip(self.counts) {
            if !self.dated && matches!(name, "band" | "age") {
                continue;
            }
            answer[name] = json!({"":0});
            for (key, tally) in counts {
                answer[name][key] = json!(tally.count);
            }
        }
        answer
    }
}
