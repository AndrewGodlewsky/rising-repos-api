//! The list an isolate holds between requests, and when it asks the site for the list again (rising-repos-site#175).
//!
//! An isolate can run several requests at once, each taking turns at an await, so a request that finds the list due
//! marks a fetch as begun before it waits on the site. The others then answer from the list held, or, when there is
//! none yet, wait for that one fetch rather than start their own (the final review of rising-repos-api#1).

use crate::list::{List, ListError};

/// How long a list is used before the site is asked for it again: a new board day reaches the search within this.
pub const REFRESH_MS: f64 = 10.0 * 60.0 * 1000.0;

/// How long a fetch may be under way before it is taken to have been lost, and another is begun.
pub const GIVE_UP_MS: f64 = 30.0 * 1000.0;

/// What a request does about the list, which `Cache::plan` says.
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Answer from the list held.
    Use,
    /// Answer from the list held, and fetch the list again behind the answer.
    RefreshBehind,
    /// No list is held and none is being fetched: fetch it, and answer once it is read.
    Fetch,
    /// No list is held and another request is fetching it: wait for that.
    Wait,
}

#[derive(Default)]
pub struct Cache {
    list: Option<List>,
    /// The parts the list held was read from, when a manifest named them.
    names: Vec<String>,
    /// When the site last answered or failed, in milliseconds since 1970, whether or not the answer was used.
    tried_at: Option<f64>,
    /// When the fetch under way began, if one is.
    fetching: Option<f64>,
}

impl Cache {
    pub fn list(&self) -> Option<&List> {
        self.list.as_ref()
    }

    /// What a request at `now_ms` does about the list. When it says to fetch, the fetch is marked as begun.
    pub fn plan(&mut self, now_ms: f64) -> Plan {
        let under_way = self.fetching.is_some_and(|began| now_ms - began < GIVE_UP_MS);
        let fresh = self.tried_at.is_some_and(|tried| now_ms - tried < REFRESH_MS);
        match (self.list.is_some(), under_way) {
            (true, true) => Plan::Use,
            (true, false) if fresh => Plan::Use,
            (false, true) => Plan::Wait,
            (held, false) => {
                self.fetching = Some(now_ms);
                if held {
                    Plan::RefreshBehind
                } else {
                    Plan::Fetch
                }
            }
        }
    }

    /// Take the site's `text` as the list. A text that cannot be read leaves the list held as it was.
    ///
    /// Only the old list's text is kept while the new one is read, so that two parsed catalogues never share the
    /// isolate's memory: at 18,000 repositories one parsed catalogue is most of a Worker's (#25). Nothing else runs
    /// meanwhile, since the parse never awaits, and a refused text has the old one read again as it was.
    pub fn accept(&mut self, text: String, now_ms: f64) -> Result<(), ListError> {
        self.refresh(now_ms, text, |list, text| list.text() == text.as_str(), List::parse)
    }

    /// Take the parts a manifest named as the catalogue, read as one (#34), as `accept` takes one text: a part that
    /// cannot be read, or a repository in two, leaves the list held as it was.
    pub fn accept_parts(&mut self, parts: Vec<String>, now_ms: f64) -> Result<(), ListError> {
        self.refresh(now_ms, parts, |list, parts| crate::shards::unchanged(list, parts), crate::shards::read)
    }

    /// As `accept_parts`, keeping the parts' names so that the next refresh can tell from the manifest alone that
    /// nothing changed. Parts that are refused leave the names of the list held as they were.
    pub fn accept_named(&mut self, names: Vec<String>, parts: Vec<String>, now_ms: f64) -> Result<(), ListError> {
        self.accept_parts(parts, now_ms)?;
        self.names = names;
        Ok(())
    }

    /// The parts the list held was read from, or none when no list is held or no manifest named it.
    pub fn names(&self) -> &[String] {
        if self.list.is_some() { &self.names } else { &[] }
    }

    /// The manifest still names the parts held: keep the list, and ask again in ten minutes.
    pub fn unchanged(&mut self, now_ms: f64) {
        self.finished(now_ms);
    }

    /// An unchanged refresh keeps the parsed rows and any search index (#41). When the data changes, only the
    /// old text stays in memory beside the new catalogue while it is read.
    fn refresh<T>(
        &mut self,
        now_ms: f64,
        data: T,
        unchanged: impl FnOnce(&List, &T) -> bool,
        read: impl FnOnce(T) -> Result<List, ListError>,
    ) -> Result<(), ListError> {
        self.finished(now_ms);
        if self.list().is_some_and(|list| unchanged(list, &data)) {
            self.names.clear();
            return Ok(());
        }
        let old = self.list.take().map(List::into_text);
        match read(data) {
            Ok(list) => {
                self.list = Some(list);
                self.names.clear();
                Ok(())
            }
            Err(error) => {
                self.list = old.and_then(|text| List::parse(text).ok());
                Err(error)
            }
        }
    }

    /// The fetch ended with nothing to use: keep the list held, and ask again in ten minutes, or, with none held, at
    /// the next request.
    pub fn failed(&mut self, now_ms: f64) {
        self.finished(now_ms);
    }

    fn finished(&mut self, now_ms: f64) {
        self.fetching = None;
        self.tried_at = Some(now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/repos.tsv");

    fn held() -> Cache {
        let mut cache = Cache::default();
        assert_eq!(cache.plan(0.0), Plan::Fetch);
        cache.accept(FIXTURE.to_string(), 0.0).unwrap();
        cache
    }

    #[test]
    fn refresh_after_ten_minutes() {
        let mut cache = held();
        assert_eq!(cache.plan(REFRESH_MS - 1.0), Plan::Use);
        assert_eq!(cache.plan(REFRESH_MS), Plan::RefreshBehind);
    }

    #[test]
    fn refresh_keeps_the_old_list_on_failure() {
        let mut cache = held();
        let later = REFRESH_MS + 5.0;
        assert_eq!(cache.plan(later), Plan::RefreshBehind);
        let before: Vec<String> = cache.list().unwrap().repos().map(|r| format!("{r:?}")).collect();
        assert_eq!(cache.accept("# rising-repos list, format 2\n".to_string(), later).unwrap_err().line, 1);
        let after: Vec<String> = cache.list().unwrap().repos().map(|r| format!("{r:?}")).collect();
        assert_eq!(before, after, "the old list is read again as it was");
        assert_eq!(cache.list().map(|list| list.repos().count()), Some(5));
        assert_eq!(cache.plan(later + 1.0), Plan::Use, "a failed refresh is not tried again at once");
        assert_eq!(cache.plan(later + REFRESH_MS), Plan::RefreshBehind);
        cache.failed(later + REFRESH_MS);
        assert_eq!(cache.list().map(|list| list.repos().count()), Some(5));
        assert_eq!(cache.plan(later + REFRESH_MS + 1.0), Plan::Use);
    }

    #[test]
    fn an_unchanged_file_keeps_its_index_and_renews_the_ten_minutes() {
        use crate::shards::tests::{board, part};
        let mut cache = Cache::default();
        let text = part(&[board("a/one", 1, "2026-11-26", 1)]);
        cache.accept(text.clone(), 0.0).unwrap();
        cache.list().unwrap().index();
        assert_eq!(cache.plan(REFRESH_MS), Plan::RefreshBehind);
        cache.accept(text, REFRESH_MS).unwrap();
        assert!(cache.list().unwrap().has_index());
        assert_eq!(cache.plan(2.0 * REFRESH_MS - 1.0), Plan::Use);
        assert_eq!(cache.plan(2.0 * REFRESH_MS), Plan::RefreshBehind);
        cache.accept(part(&[board("a/two", 1, "2026-11-26", 1)]), 2.0 * REFRESH_MS).unwrap();
        assert!(!cache.list().unwrap().has_index());
        assert_eq!(cache.list().unwrap().repos().next().unwrap().full_name, "a/two");
    }

    #[test]
    fn unchanged_parts_keep_the_index_but_a_shorter_catalogue_drops_the_last_row() {
        use crate::shards::tests::{board, part};
        let mut cache = Cache::default();
        let first = part(&[board("a/one", 1, "2026-11-26", 1)]);
        let second = part(&[board("b/two", 2, "2026-11-26", 2)]);
        let parts = vec![first.trim_end_matches('\n').to_string(), second];
        cache.accept_parts(parts.clone(), 0.0).unwrap();
        cache.list().unwrap().index();
        cache.accept_parts(parts, REFRESH_MS).unwrap();
        assert!(cache.list().unwrap().has_index());
        cache.accept_parts(vec![first], 2.0 * REFRESH_MS).unwrap();
        assert_eq!(cache.list().unwrap().len(), 1);
        assert!(!cache.list().unwrap().has_index());
    }

    #[test]
    fn the_names_kept_are_always_those_of_the_list_held() {
        use crate::shards::tests::{board, part};
        let names = |name: &str| vec![format!("/catalogue/{name}.tsv")];
        let one = vec![part(&[board("a/one", 1, "2026-11-26", 1)])];
        let two = vec![part(&[board("a/two", 1, "2026-11-26", 1)])];
        let mut cache = Cache::default();
        assert!(cache.accept_named(names("bad"), vec!["bad".into()], 0.0).is_err());
        assert!(cache.names().is_empty(), "no list is held, so the next fetch must read the parts");
        cache.accept_named(names("one"), one.clone(), 0.0).unwrap();
        assert_eq!(cache.names(), names("one"));
        cache.accept_named(names("same"), one.clone(), 1.0).unwrap();
        assert_eq!(cache.names(), names("same"), "the same rows under another name");
        assert!(cache.accept_named(names("bad"), vec!["bad".into()], 2.0).is_err());
        assert_eq!(cache.names(), names("same"), "a refused refresh keeps the list and its names");
        cache.accept_named(names("two"), two, 3.0).unwrap();
        assert_eq!(cache.names(), names("two"));
        cache.accept(one[0].clone(), 4.0).unwrap();
        assert!(cache.names().is_empty(), "one whole file has no parts");
    }

    #[test]
    fn an_unchanged_manifest_keeps_the_index_and_renews_the_ten_minutes() {
        use crate::shards::tests::{board, part};
        let mut cache = Cache::default();
        let one = vec![part(&[board("a/one", 1, "2026-11-26", 1)])];
        cache.accept_named(vec!["/catalogue/part-01-0a1b2c3d.tsv".into()], one, 0.0).unwrap();
        cache.list().unwrap().index();
        assert_eq!(cache.plan(REFRESH_MS), Plan::RefreshBehind);
        cache.unchanged(REFRESH_MS);
        assert!(cache.list().unwrap().has_index());
        assert_eq!(cache.names().len(), 1);
        assert_eq!(cache.plan(2.0 * REFRESH_MS - 1.0), Plan::Use);
        assert_eq!(cache.plan(2.0 * REFRESH_MS), Plan::RefreshBehind);
    }

    #[test]
    fn splitting_a_whole_file_still_checks_that_ids_are_unique() {
        use crate::shards::tests::{board, part};
        let mut cache = Cache::default();
        let a = board("a/one", 1, "2026-11-26", 1);
        let b = board("b/two", 1, "2026-11-26", 2);
        cache.accept(part(&[a.clone(), b.clone()]), 0.0).unwrap();
        let error = cache.accept_parts(vec![part(&[a]), part(&[b])], REFRESH_MS).unwrap_err();
        assert_eq!(error.part, Some(2));
        assert_eq!(cache.list().unwrap().len(), 2);
    }

    #[test]
    fn parts_replace_the_catalogue_and_a_bad_part_keeps_the_one_held() {
        use crate::shards::tests::{board, part};
        let mut cache = Cache::default();
        assert_eq!(cache.plan(0.0), Plan::Fetch);
        let good = vec![part(&[board("a/one", 1, "2026-11-26", 1)]), part(&[board("b/two", 2, "2026-11-26", 2)])];
        let bad = vec![part(&[board("a/one", 1, "2026-11-26", 1)]), part(&[board("a/again", 1, "2026-11-26", 2)])];
        assert!(cache.accept_parts(bad.clone(), 0.0).is_err());
        assert!(cache.list().is_none(), "nothing held, so the next request answers 503 and tries again");
        assert_eq!(cache.plan(1.0), Plan::Fetch);
        cache.accept_parts(good, 1.0).unwrap();
        let names = |cache: &Cache| cache.list().unwrap().repos().map(|r| r.full_name.to_string()).collect::<Vec<_>>();
        assert_eq!(names(&cache), ["a/one", "b/two"]);
        assert_eq!(cache.plan(REFRESH_MS + 1.0), Plan::RefreshBehind);
        assert_eq!(cache.accept_parts(bad, REFRESH_MS + 1.0).unwrap_err().part, Some(2));
        assert_eq!(names(&cache), ["a/one", "b/two"], "the catalogue held is kept");
        assert_eq!(cache.plan(REFRESH_MS + 2.0), Plan::Use);
        // A catalogue in parts replaces one read whole, and the other way round.
        cache.accept(part(&[board("z/whole", 9, "2026-11-26", 1)]), 2.0 * REFRESH_MS).unwrap();
        assert_eq!(names(&cache), ["z/whole"]);
    }

    #[test]
    fn with_no_list_held_every_request_tries_again() {
        let mut cache = Cache::default();
        assert_eq!(cache.plan(0.0), Plan::Fetch);
        assert!(cache.accept(String::new(), 0.0).is_err());
        assert!(cache.list().is_none());
        assert_eq!(cache.plan(1.0), Plan::Fetch);
        cache.failed(2.0);
        assert_eq!(cache.plan(3.0), Plan::Fetch);
    }

    #[test]
    fn requests_during_a_fetch_do_not_fetch_again() {
        let mut cache = Cache::default();
        assert_eq!(cache.plan(0.0), Plan::Fetch);
        assert_eq!(cache.plan(10.0), Plan::Wait);
        assert_eq!(cache.plan(20.0), Plan::Wait);
        cache.accept(FIXTURE.to_string(), 380.0).unwrap();
        assert_eq!(cache.plan(381.0), Plan::Use);

        let due = 380.0 + REFRESH_MS;
        assert_eq!(cache.plan(due), Plan::RefreshBehind);
        assert_eq!(cache.plan(due + 10.0), Plan::Use);
        assert_eq!(cache.plan(due + 20.0), Plan::Use);
    }

    #[test]
    fn a_fetch_that_never_ends_is_given_up() {
        let mut cache = Cache::default();
        assert_eq!(cache.plan(0.0), Plan::Fetch);
        assert_eq!(cache.plan(GIVE_UP_MS - 1.0), Plan::Wait);
        assert_eq!(cache.plan(GIVE_UP_MS), Plan::Fetch);

        let mut cache = held();
        assert_eq!(cache.plan(REFRESH_MS), Plan::RefreshBehind);
        assert_eq!(cache.plan(REFRESH_MS + GIVE_UP_MS - 1.0), Plan::Use);
        assert_eq!(cache.plan(REFRESH_MS + GIVE_UP_MS), Plan::RefreshBehind);
    }
}
