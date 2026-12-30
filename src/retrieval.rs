//! Intent retrieval for discovery (#24): field-weighted BM25F scoring, compound and spelling recovery, and a curated
//! table of developer acronyms. Literal searches never come here, so their exact matching is unchanged.
//!
//! A query word becomes a concept: the word itself and the terms that may stand for it. A concept matches where any of
//! its terms starts a word, so `photo` finds `photos` but `pi` never matches inside `api`. Short terms must also end a
//! word. Names keep substring matching for longer terms, because `Win11Debloat` lowercases to one run of letters.
//!
//! The catalogue is read once per query at most, and only where a filter of word starts says a term may be: each
//! repository keeps 256 bytes of it, built with the rest of the `Index` on the first intent search.
use crate::list::{List, Repo};
use std::cell::OnceCell;
use std::collections::HashMap;

pub const FIELDS: usize = 10;
/// The order #24 and #25 set: name, topics, the products it is an alternative to, generated headline, search phrases,
/// generated summary, how it works, then the owner's description. Format 3 adds the third, fifth and seventh; an older
/// catalogue leaves them empty, which scores nothing and changes no other field's weight. Format 4 adds the last two,
/// the products a repository plugs into and those it is built on (rising-repos-site#659). They weigh little: a plugin
/// for a product should come after the products that are like it.
pub const SOURCE: [&str; FIELDS] = [
    "name",
    "topic",
    "alternatives",
    "generated headline",
    "search phrases",
    "generated summary",
    "generated how",
    "owner description",
    "integrations",
    "built on",
];
/// The first of the two fields that name what a repository works with rather than what it is.
const PLUGS: usize = 8;
const WEIGHT: [f32; FIELDS] = [5.0, 3.0, 2.8, 2.5, 2.0, 1.5, 1.2, 1.0, 1.0, 1.0];
/// Length normalisation per field. A long summary says more words without saying more about each one.
const B: [f32; FIELDS] = [0.3, 0.3, 0.3, 0.5, 0.5, 0.75, 0.75, 0.75, 0.3, 0.3];
const K1: f32 = 1.2;
/// Counting more than a few occurrences of one term in one field adds no evidence.
const CAP: u32 = 4;
/// A partial match must keep at least this share of the query's IDF mass (#24).
pub const QUORUM: f32 = 0.3;
/// A word found in fewer repositories than this may be misspelt.
const KNOWN: u32 = 3;
/// A spelling is only offered when this many repositories use it.
const OFFERED: u32 = 5;
const CORRECTIONS: usize = 3;
/// The most terms one concept may look for, which bounds a query's work with `WORD_LIMIT`.
const TERMS: usize = 8;
/// The most concepts a query has: one a word.
const CONCEPTS: usize = crate::route::WORD_LIMIT;
const _: () = assert!(CONCEPTS <= u16::BITS as usize);

/// Bidirectional groups: any member of a group stands for the others (#24). Unsupervised co-occurrence is deliberately
/// absent: on the catalogue it drifted from `notion` to `slack` through integration lists.
const GROUPS: &[&[&str]] = &[
    &["k8s", "kubernetes"],
    &["postgres", "postgresql"],
    &["tts", "text-to-speech", "text to speech"],
    &["stt", "speech-to-text", "speech to text", "speech recognition"],
    &["ocr", "optical character recognition", "scanned"],
    &["tui", "terminal ui", "terminal user interface", "terminal"],
    &["wasm", "webassembly"],
    &["orm", "object-relational", "object relational"],
    &["llm", "large language model"],
    &["rag", "retrieval-augmented", "retrieval augmented"],
    &["mcp", "model context protocol"],
    &["cli", "command-line", "command line"],
    &["gui", "graphical user interface", "graphical interface"],
    &["s3", "object storage"],
    &["selfhosted", "self-hosted", "self-host", "self host", "selfhost"],
    &["js", "javascript"],
    &["ts", "typescript"],
    &["ml", "machine learning"],
    &["nlp", "natural language processing"],
    &["e2e", "end-to-end"],
    &["2fa", "two-factor", "mfa", "multi-factor"],
    &["i18n", "internationalization", "internationalisation"],
    &["a11y", "accessibility"],
];

/// One-way aliases: a narrower name may stand for its family, but the family does not stand for it.
const NARROWER: &[(&str, &[&str])] = &[("k3s", &["kubernetes"])];

/// Related terms that each satisfy only their own concept. A separate platform or other word still has to match.
fn related(word: &str) -> &'static [&'static str] {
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
        "backup" | "backups" => &["backup", "back up", "snapshot"],
        "mac" | "macos" => &["macos", "mac os", "os x"],
        "alternative" | "alternatives" => &["alternative", "replacement", "drop-in"],
        _ => &[],
    }
}

fn aliases(word: &str) -> impl Iterator<Item = &'static str> + '_ {
    let groups = GROUPS.iter().filter(move |g| g.contains(&word)).flat_map(|g| g.iter().copied());
    let narrower = NARROWER.iter().filter(move |(w, _)| *w == word).flat_map(|(_, to)| to.iter().copied());
    groups.chain(narrower).filter(move |t| *t != word)
}

fn known_alias(word: &str) -> bool {
    GROUPS.iter().any(|g| g.contains(&word)) || NARROWER.iter().any(|(w, _)| *w == word)
}

/// A weaker result can never silently lose the platform or deployment model the visitor asked for (#516).
pub fn required(word: &str) -> bool {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Word,
    Variant,
    Alias,
    Related,
    Corrected,
}

#[derive(Debug)]
pub struct Term {
    pub text: String,
    weight: f32,
    /// A short term must end a word too, allowing a plural `s`, so that `orm` does not match `format`.
    whole: bool,
    pub kind: Kind,
}

impl Term {
    fn new(text: &str, weight: f32, kind: Kind) -> Term {
        let whole = text.len() <= 3 && text.bytes().all(|b| b.is_ascii_alphanumeric());
        Term { text: text.to_string(), weight, whole, kind }
    }
}

#[derive(Debug)]
pub struct Concept {
    pub word: String,
    pub terms: Vec<Term>,
    /// A platform the visitor named, or the product in `X alternative`, which a partial match may never drop.
    pub required: bool,
    /// The product in `X alternative`. A project that plugs into X or is built on it does not replace it, so the two
    /// fields that say so are no evidence for this word (rising-repos-site#659).
    pub replaced: bool,
}

fn joiner(b: u8) -> bool {
    matches!(b, b'-' | b'.' | b'_')
}

/// A word without its hyphens, dots and underscores: `yt-dlp` is `ytdlp`.
pub fn squash(word: &str) -> String {
    word.chars().filter(|c| !matches!(c, '-' | '.' | '_')).collect()
}

/// A word that might be a misspelling: four or more ASCII letters or digits, at least one a letter.
fn spellable(word: &str) -> bool {
    word.len() >= 4 && word.bytes().all(|b| b.is_ascii_alphanumeric()) && word.bytes().any(|b| b.is_ascii_alphabetic())
}

/// The concepts of an intent query. `anchor` is the product named in `X alternative`, if any.
pub fn concepts(words: &[String], anchor: Option<&str>, list: &List) -> Vec<Concept> {
    let index = list.index();
    words
        .iter()
        .map(|word| {
            let mut terms: Vec<Term> = vec![];
            let mut add = |text: &str, weight: f32, kind: Kind| {
                if !text.is_empty() && !terms.iter().any(|t| t.text == text) {
                    terms.push(Term::new(text, weight, kind));
                }
            };
            add(word, 1.0, Kind::Word);
            let mut forms = vec![word.clone()];
            if word.bytes().any(joiner) {
                // `yt-dlp` also matches `ytdlp` and `yt dlp`.
                let joined = squash(word);
                if joined.len() >= 4 {
                    add(&joined, 1.0, Kind::Variant);
                    add(&word.replace(['-', '.', '_'], " "), 1.0, Kind::Variant);
                    forms.push(joined);
                }
            } else if let Some(compound) = index.compounds.get(word.as_str()) {
                // `selfhosted` also matches `self-hosted`, as the catalogue writes it.
                add(compound, 1.0, Kind::Variant);
                add(&compound.replace(['-', '.', '_'], " "), 1.0, Kind::Variant);
                forms.push(compound.to_string());
            }
            let mut aliased = false;
            for form in &forms {
                for alias in aliases(form) {
                    aliased = true;
                    add(alias, 0.9, Kind::Alias);
                }
            }
            for term in related(word) {
                add(term, 0.7, Kind::Related);
            }
            // Spelling recovery only for a word the catalogue barely uses, never for a normal word (#24).
            if forms.len() == 1 && !aliased && !known_alias(word) && spellable(word) && index.usage(list, word) < KNOWN
            {
                for (spelling, distance) in index.vocabulary(list).corrections(word) {
                    let weight = if distance == 1 { 0.8 } else { 0.6 };
                    add(&spelling, weight, Kind::Corrected);
                    for alias in aliases(&spelling) {
                        add(alias, weight * 0.9, Kind::Alias);
                    }
                }
            }
            // A term that another term starts already matches nothing new, unless it carries more weight.
            let mut kept: Vec<Term> = vec![];
            terms.sort_by_key(|t| t.text.len());
            for term in terms {
                let covered =
                    kept.iter().any(|k| !k.whole && term.text.starts_with(&k.text) && k.weight >= term.weight);
                if !covered && kept.len() < TERMS {
                    kept.push(term);
                }
            }
            kept.sort_by_key(|t| t.kind != Kind::Word);
            let replaced = anchor == Some(word.as_str());
            Concept { word: word.clone(), terms: kept, required: required(word) || replaced, replaced }
        })
        .collect()
}

/// A repository's searchable fields, lowercased, in `SOURCE` order.
pub fn fields<'a>(repo: &Repo<'a>) -> Option<[&'a str; FIELDS]> {
    let detail = repo.detail?;
    let (name, description) = repo.haystack.split_once(' ')?;
    let mut parts = detail.keywords.splitn(8, '\t');
    let [headline, topics, summary, alternatives, phrases, how, integrations, built_on] =
        std::array::from_fn(|_| parts.next().unwrap_or(""));
    Some([name, topics, alternatives, headline, phrases, summary, how, description, integrations, built_on])
}

fn starts_word(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(char::is_alphanumeric)
}

fn ends_word(text: &str, at: usize) -> bool {
    let mut rest = text[at..].chars();
    match rest.next() {
        None => true,
        Some('s') => !rest.next().is_some_and(char::is_alphanumeric),
        Some(c) => !c.is_alphanumeric(),
    }
}

/// How often `term` occurs in `text` as the start of a word, up to `limit`. Only terms the word-start scan cannot
/// see come here: longer terms inside a name, and terms that begin outside ASCII.
fn count(text: &str, term: &Term, in_name: bool, limit: u32) -> u32 {
    let needle = term.text.as_str();
    // Text in a script without spaces between words, and longer terms in a name, match anywhere.
    let anywhere = (in_name && !term.whole) || !needle.chars().next().is_some_and(|c| c.is_ascii());
    let mut found = 0;
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        from = end;
        if (anywhere || starts_word(text, start)) && (!term.whole || ends_word(text, end)) {
            found += 1;
            if found == limit {
                break;
            }
        }
    }
    found
}

/// ASCII letters and digits, by byte.
const ALNUM: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = (byte as u8).is_ascii_alphanumeric();
        byte += 1;
    }
    table
};

/// Visit each place in `text` where an ASCII letter or digit starts a word, saying that it does. With `inside`, also
/// visit every other ASCII letter or digit, for a name, where a longer term may sit inside a word.
fn word_starts(text: &str, inside: bool, mut visit: impl FnMut(usize, bool)) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !ALNUM[usize::from(bytes[at])] {
            at += 1;
            continue;
        }
        visit(at, at == 0 || bytes[at - 1] < 0x80 || starts_word(text, at));
        at += 1;
        while at < bytes.len() && ALNUM[usize::from(bytes[at])] {
            if inside {
                visit(at, false);
            }
            at += 1;
        }
    }
}

/// The keys a word puts in its repository's filter: its first four letters, or the whole of a shorter word, and its
/// first six letters too when it has them, so that `optimiz` need not read every repository saying `optional`.
fn keys(word: &[u8]) -> impl Iterator<Item = [u16; 3]> + '_ {
    std::iter::once(key(word, 4)).chain((word.len() >= 6).then(|| key(word, 6)))
}

/// The key a query word must find: a word it starts has the same first six letters, or the same first four.
fn probe(word: &[u8]) -> [u16; 3] {
    key(word, if word.len() >= 6 { 6 } else { 4 })
}

fn key(word: &[u8], length: usize) -> [u16; 3] {
    let used = word.len().min(length);
    let mut x = (length << 4 | used) as u64;
    for &byte in &word[..used] {
        x = x << 8 | u64::from(byte);
    }
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    let bits = BLOOM as u64 - 1;
    [(x & bits) as u16, ((x >> 21) & bits) as u16, ((x >> 42) & bits) as u16]
}

/// Bits in each repository's filter of word starts: 256 bytes a repository.
const BLOOM: usize = 2048;
const LANES: usize = BLOOM / 64;

fn set(bits: &[u64], at: usize) -> bool {
    bits[at / 64] & (1 << (at % 64)) != 0
}

/// A query's terms, ready to match. A term that starts a word in a field starts an ASCII word there, and a longer
/// term inside a name starts a stretch of a word there, so a repository whose filter lacks every term's key cannot
/// match, and is never read. A term starting outside ASCII reads every repository.
pub struct Matcher<'q> {
    concepts: &'q [Concept],
    /// Each term's concept and place in it.
    terms: Vec<(usize, usize)>,
    /// The terms starting with each byte, a bit each.
    first: [u64; 256],
    /// Terms the scan of ASCII words cannot see.
    odd: Vec<usize>,
    keys: Vec<[u16; 3]>,
    all: bool,
}

const _: () = assert!(CONCEPTS * TERMS <= u64::BITS as usize);

impl<'q> Matcher<'q> {
    pub fn new(concepts: &'q [Concept]) -> Matcher<'q> {
        let mut m = Matcher { concepts, terms: vec![], first: [0; 256], odd: vec![], keys: vec![], all: false };
        for (c, concept) in concepts.iter().enumerate() {
            for (t, term) in concept.terms.iter().enumerate() {
                let g = m.terms.len();
                m.terms.push((c, t));
                let bytes = term.text.as_bytes();
                if !ALNUM[usize::from(bytes[0])] {
                    m.odd.push(g);
                    m.all = true;
                    continue;
                }
                m.first[usize::from(bytes[0])] |= 1 << g;
                let first = bytes.iter().take_while(|&&b| ALNUM[usize::from(b)]).count();
                m.keys.push(probe(&bytes[..first]));
                if term.whole {
                    m.keys.push(probe(format!("{}s", term.text).as_bytes()));
                }
            }
        }
        m
    }

    /// Whether repository `doc`, counted in the list's order, may match any term.
    pub fn admits(&self, index: &Index, doc: usize) -> bool {
        let lanes = &index.blooms[doc * LANES..(doc + 1) * LANES];
        self.all || self.keys.iter().any(|k| k.iter().all(|&bit| set(lanes, bit.into())))
    }

    fn term(&self, g: usize) -> &Term {
        let (c, t) = self.terms[g];
        &self.concepts[c].terms[t]
    }

    /// Match every concept against a repository's fields. With `presence`, the caller only needs the mask
    /// to count repositories, so skip scoring and stop once every concept has matched.
    pub fn profile(&self, text: &[&str; FIELDS], avg: &[f32; FIELDS], presence: bool) -> Profile {
        let n = self.concepts.len();
        let full = ((1u32 << n) - 1) as u16;
        let mut found = Profile { mask: 0, tf: [0.0; CONCEPTS], best: [None; CONCEPTS] };
        let mut strongest = [0f32; CONCEPTS];
        let mut counts = [0u32; CONCEPTS * TERMS];
        for (f, field) in text.iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            counts[..self.terms.len()].fill(0);
            let bytes = field.as_bytes();
            let name = f == 0;
            word_starts(field, name, |at, start| {
                let mut waiting = self.first[usize::from(bytes[at])];
                while waiting != 0 {
                    let g = waiting.trailing_zeros() as usize;
                    waiting &= waiting - 1;
                    let term = self.term(g);
                    // In a name, a longer term may start anywhere. Elsewhere, and for a short term, a word must start.
                    if counts[g] == CAP || !(start || (name && !term.whole)) {
                        continue;
                    }
                    let end = at + term.text.len();
                    if bytes[at..].starts_with(term.text.as_bytes()) && (!term.whole || ends_word(field, end)) {
                        counts[g] += 1;
                    }
                }
            });
            for &g in &self.odd {
                counts[g] = count(field, self.term(g), name, CAP);
            }
            let norm = 1.0 - B[f] + B[f] * field.len() as f32 / avg[f].max(1.0);
            for (g, &k) in counts.iter().enumerate().take(self.terms.len()) {
                if k == 0 {
                    continue;
                }
                let (c, t) = self.terms[g];
                if f >= PLUGS && self.concepts[c].replaced {
                    continue;
                }
                found.mask |= 1 << c;
                if presence {
                    continue;
                }
                let term = self.term(g);
                found.tf[c] += WEIGHT[f] * term.weight * k as f32 / norm;
                let strength = WEIGHT[f] * term.weight;
                if strength > strongest[c] {
                    strongest[c] = strength;
                    found.best[c] = Some((f, t));
                }
            }
            if presence && found.mask == full {
                break;
            }
        }
        found
    }
}

/// What one repository says about each concept.
pub struct Profile {
    /// Bit `c` is set when concept `c` matched anywhere.
    pub mask: u16,
    /// Each concept's term frequency, weighted by field and normalised by field length.
    tf: [f32; CONCEPTS],
    /// The strongest place each concept matched: field and term.
    best: [Option<(usize, usize)>; CONCEPTS],
}

impl Profile {
    /// The BM25F score of the matched concepts under `idf`.
    pub fn score(&self, idf: &[f32]) -> f32 {
        self.tf.iter().zip(idf).map(|(&tf, &idf)| idf * tf * (K1 + 1.0) / (K1 + tf)).sum()
    }

    /// Why each matched concept matched, and the words of those that did not.
    pub fn explain(&self, concepts: &[Concept]) -> (Vec<String>, Vec<String>) {
        let mut why = vec![];
        let mut omitted = vec![];
        for (concept, best) in concepts.iter().zip(&self.best) {
            let Some((field, term)) = *best else {
                omitted.push(concept.word.clone());
                continue;
            };
            let source = SOURCE[field];
            let term = &concept.terms[term];
            let word = &concept.word;
            why.push(match term.kind {
                Kind::Word => format!("{word} in {source}"),
                Kind::Corrected => format!("{word} corrected to {} in {source}", term.text),
                _ => format!("{word} via {} in {source}", term.text),
            });
        }
        (why, omitted)
    }
}

/// Inverse document frequency over the whole catalogue, so that filters never change what a word is worth.
pub fn idf(documents: usize, df: u32) -> f32 {
    let (n, df) = (documents as f32, df as f32);
    (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
}

/// A fast hash for the catalogue's own words. The catalogue is the site's data, so a seeded hash buys nothing.
#[derive(Default, Clone, Copy)]
struct Fx(u64);

impl std::hash::Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(byte)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type Fast = std::hash::BuildHasherDefault<Fx>;

/// What the catalogue says about its own words, built once per catalogue on the first intent search.
pub struct Index {
    /// A compound without its hyphens or dots, such as `selfhosted`, and the form the catalogue uses most.
    compounds: HashMap<Box<str>, Box<str>, Fast>,
    /// Each repository's filter of word starts, `LANES` words each, in the list's order.
    blooms: Vec<u64>,
    /// The average length of each field, in bytes.
    pub avg: [f32; FIELDS],
    pub documents: usize,
    /// The words spellings are corrected to, built only when a query first needs one.
    vocabulary: OnceCell<Vocabulary>,
}

impl Index {
    pub fn build(list: &List) -> Index {
        // Each value is the number of documents and the last document seen, so a compound counts once per document.
        let mut joined: HashMap<&str, (u32, u32), Fast> = HashMap::default();
        let mut total = [0f64; FIELDS];
        let mut documents = 0u32;
        let mut blooms = Vec::with_capacity(list.len() * LANES);
        for repo in list.repos() {
            let at = blooms.len();
            blooms.resize(at + LANES, 0u64);
            let (Some(f), Some(detail)) = (fields(&repo), repo.detail) else { continue };
            documents += 1;
            for (sum, text) in total.iter_mut().zip(f) {
                *sum += text.len() as f64;
            }
            let lanes = &mut blooms[at..];
            let mut put = |word: &[u8]| {
                for bit in keys(word).flatten() {
                    lanes[usize::from(bit) / 64] |= 1 << (bit % 64);
                }
            };
            // A longer term may sit inside a name's word, as `debloat` does in `win11debloat`.
            for word in f[0].split(|c: char| !c.is_ascii_alphanumeric()) {
                for at in 1..word.len() {
                    put(&word.as_bytes()[at..]);
                }
            }
            for text in [repo.haystack, detail.keywords.as_str()] {
                spans(text, |word, compound, clean| {
                    if !compound {
                        put(word.as_bytes());
                    } else if clean {
                        let entry = joined.entry(word).or_insert((0, 0));
                        if entry.1 != documents {
                            *entry = (entry.0 + 1, documents);
                        }
                    }
                });
            }
        }
        let mut compounds: HashMap<Box<str>, (&str, u32), Fast> = HashMap::default();
        for (compound, (df, _)) in joined {
            if df < 2 {
                continue;
            }
            let key = squash(compound);
            let lettered =
                compound.split(['-', '.', '_']).filter(|p| p.bytes().any(|b| b.is_ascii_alphabetic())).take(2).count();
            if key.len() < 4 || lettered < 2 {
                continue;
            }
            let entry = compounds.entry(key.into()).or_insert((compound, df));
            if df > entry.1 || (df == entry.1 && compound < entry.0) {
                *entry = (compound, df);
            }
        }
        let compounds = compounds.into_iter().map(|(k, (v, _))| (k, v.into())).collect();
        let avg = total.map(|sum| if documents == 0 { 1.0 } else { (sum / documents as f64) as f32 });
        let documents = documents as usize;
        Index { compounds, blooms, avg, documents, vocabulary: OnceCell::new() }
    }

    /// How many repositories a search for `word` alone would match, counting no further than `KNOWN`.
    fn usage(&self, list: &List, word: &str) -> u32 {
        let alone = [Concept { word: word.into(), terms: vec![Term::new(word, 1.0, Kind::Word)], required: false, replaced: false }];
        let matcher = Matcher::new(&alone);
        let mut used = 0;
        for doc in 0..list.len() {
            if !matcher.admits(self, doc) {
                continue;
            }
            let Some(text) = fields(&list.repo_at(doc)) else { continue };
            if matcher.profile(&text, &self.avg, true).mask != 0 {
                used += 1;
                if used == KNOWN {
                    break;
                }
            }
        }
        used
    }

    fn vocabulary(&self, list: &List) -> &Vocabulary {
        self.vocabulary.get_or_init(|| Vocabulary::build(list))
    }

    /// Heap bytes held, for the budget check in `checks::published_examples`.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.compounds.iter().map(|(k, v)| k.len() + v.len() + 40).sum::<usize>()
            + self.blooms.len() * 8
            + self.vocabulary.get().map_or(0, |v| v.text.len() + v.words.len() * 8)
    }
}

/// Every word at least `OFFERED` repositories use, sorted, which a misspelt word may be corrected to.
struct Vocabulary {
    text: String,
    /// Each word's end in `text` and its document frequency. A word starts where the previous one ends.
    words: Vec<(u32, u32)>,
}

impl Vocabulary {
    fn build(list: &List) -> Vocabulary {
        let mut tokens: HashMap<&str, (u32, u32), Fast> = HashMap::default();
        for (doc, repo) in list.repos().enumerate() {
            let Some(detail) = repo.detail else { continue };
            for text in [repo.haystack, detail.keywords.as_str()] {
                spans(text, |word, compound, clean| {
                    if !compound && clean && word.len() >= 4 {
                        let entry = tokens.entry(word).or_insert((0, u32::MAX));
                        if entry.1 != doc as u32 {
                            *entry = (entry.0 + 1, doc as u32);
                        }
                    }
                });
            }
        }
        let mut kept: Vec<(&str, u32)> =
            tokens.into_iter().filter(|(_, (df, _))| *df >= OFFERED).map(|(t, (df, _))| (t, df)).collect();
        kept.sort_unstable();
        let mut text = String::with_capacity(kept.iter().map(|(t, _)| t.len()).sum());
        let mut words = Vec::with_capacity(kept.len());
        for (token, df) in kept {
            text.push_str(token);
            words.push((text.len() as u32, df));
        }
        Vocabulary { text, words }
    }

    fn word(&self, at: usize) -> &str {
        let start = if at == 0 { 0 } else { self.words[at - 1].0 as usize };
        &self.text[start..self.words[at].0 as usize]
    }

    /// Spellings within the issue's edit distance, closest and then most used first: one edit for four to six
    /// characters, two for seven or more, counting a swap of neighbours as one (Damerau-Levenshtein).
    fn corrections(&self, word: &str) -> Vec<(String, usize)> {
        let length = word.len();
        let limit = match length {
            0..=3 => return vec![],
            4..=6 => 1,
            _ => 2,
        };
        let mut found: Vec<(usize, std::cmp::Reverse<u32>, &str)> = vec![];
        for at in 0..self.words.len() {
            let candidate = self.word(at);
            if candidate.len().abs_diff(length) > limit {
                continue;
            }
            if let Some(distance) = distance(word.as_bytes(), candidate.as_bytes(), limit) {
                found.push((distance, std::cmp::Reverse(self.words[at].1), candidate));
            }
        }
        found.sort_unstable();
        let closest = found.first().map(|f| f.0);
        found
            .into_iter()
            .take_while(|f| Some(f.0) == closest)
            .take(CORRECTIONS)
            .map(|(d, _, w)| (w.to_string(), d))
            .collect()
    }
}

/// Call `found` with each ASCII word of `text`, and with each compound of words joined by hyphens, dots or
/// underscores. The last argument says whether the word stands clear of another script: `ai赋能` holds the ASCII
/// word `ai` for the filter, but it is not a word of the vocabulary.
fn spans<'a>(text: &'a str, mut found: impl FnMut(&'a str, bool, bool)) {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphanumeric() {
            at += 1;
            continue;
        }
        let start = at;
        let mut joined = false;
        while at < bytes.len() {
            if !bytes[at].is_ascii_alphanumeric() {
                if !joiner(bytes[at]) {
                    break;
                }
                joined = true;
            }
            at += 1;
        }
        let clean = !((start > 0 && bytes[start - 1] >= 0x80) || (at < bytes.len() && bytes[at] >= 0x80));
        let mut span = &text[start..at];
        // An ordinary word already has both boundaries. Only a joined span needs a second scan (#41).
        if !joined {
            found(span, false, clean);
            continue;
        }
        while span.ends_with(['-', '.', '_']) {
            span = &span[..span.len() - 1];
        }
        let mut words = 0;
        for word in span.split(['-', '.', '_']) {
            if !word.is_empty() {
                words += 1;
                found(word, false, clean);
            }
        }
        if words > 1 && !span.contains("--") && !span.contains("..") && span.len() <= 40 {
            found(span, true, clean);
        }
    }
}

/// The optimal string alignment distance between `a` and `b`, or nothing when it exceeds `limit`.
fn distance(a: &[u8], b: &[u8], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let width = b.len() + 1;
    let mut before: Vec<usize> = vec![0; width];
    let mut previous: Vec<usize> = (0..width).collect();
    let mut current = vec![0; width];
    for i in 1..=a.len() {
        current[0] = i;
        let mut lowest = current[0];
        for j in 1..width {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut value = (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(before[j - 2] + 1);
            }
            current[j] = value;
            lowest = lowest.min(value);
        }
        if lowest > limit {
            return None;
        }
        std::mem::swap(&mut before, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    Some(previous[b.len()]).filter(|&d| d <= limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_counts_a_swap_of_neighbours_as_one_edit() {
        assert_eq!(distance(b"webrct", b"webrtc", 1), Some(1));
        assert_eq!(distance(b"kubernets", b"kubernetes", 2), Some(1));
        assert_eq!(distance(b"promethus", b"prometheus", 2), Some(1));
        assert_eq!(distance(b"postgress", b"postgres", 2), Some(1));
        assert_eq!(distance(b"postgress", b"postgresql", 2), Some(2));
        assert_eq!(distance(b"deblote", b"delete", 1), None);
        assert_eq!(distance(b"abc", b"abc", 0), Some(0));
    }

    #[test]
    fn words_start_where_letters_start_and_short_words_end_too() {
        let term = |text: &str| Term::new(text, 1.0, Kind::Word);
        assert_eq!(count("a fast api client", &term("pi"), false, 4), 0);
        assert_eq!(count("runs on a raspberry pi", &term("pi"), false, 4), 1);
        assert_eq!(count("a format for platforms", &term("orm"), false, 4), 0);
        assert_eq!(count("an orm and orms", &term("orm"), false, 4), 2);
        assert_eq!(count("photos and photography", &term("photo"), false, 4), 2);
        assert_eq!(count("raphire/win11debloat", &term("debloat"), true, 4), 1);
        assert_eq!(count("ai赋能的开源相册工具", &term("相册"), false, 4), 1);
        let mut starts = vec![];
        word_starts("an api, é-pi and épi 2fa", false, |at, start| starts.push((at, start)));
        assert_eq!(starts, [(0, true), (3, true), (11, true), (14, true), (20, false), (23, true)]);
        starts.clear();
        word_starts("a/win11", true, |at, start| starts.push((at, start)));
        assert_eq!(starts, [(0, true), (2, true), (3, false), (4, false), (5, false), (6, false)]);
    }

    #[test]
    fn counting_and_ranking_agree_across_empty_fields_and_product_mentions() {
        let concepts = ["api", "linux", "docker"].map(|word| Concept {
            word: word.into(),
            terms: vec![Term::new(word, 1.0, Kind::Word)],
            required: false,
            replaced: word == "docker",
        });
        let matcher = Matcher::new(&concepts);
        let mut text = [""; FIELDS];
        text[0] = "tools/api";
        text[PLUGS] = "linux docker";
        let counted = matcher.profile(&text, &[1.0; FIELDS], true);
        let ranked = matcher.profile(&text, &[1.0; FIELDS], false);
        assert_eq!(counted.mask, 0b011);
        assert_eq!(ranked.mask, counted.mask);
        assert_eq!(ranked.explain(&concepts).1, ["docker"]);
        assert!(ranked.score(&[1.0; 3]) > 0.0);
    }

    #[test]
    fn plain_words_and_compounds_keep_their_boundaries_beside_other_scripts() {
        let mut seen = vec![];
        spans("rust étool ai中 beta. self-hosted", |t, c, clean| seen.push((t, c, clean)));
        assert_eq!(seen, [
            ("rust", false, true), ("tool", false, false), ("ai", false, false), ("beta", false, true),
            ("self", false, true), ("hosted", false, true), ("self-hosted", true, true),
        ]);
    }

    #[test]
    fn compounds_count_distinct_repositories_and_break_ties_by_spelling() {
        use crate::shards::tests::{board, part};
        let row = |id, text: &str| board(&format!("a/tool{id}"), id, "2026-11-26", 1).replace("A tool.", text);
        let list = List::parse(part(&[
            row(1, "single-use single-use self.hosted run-time run.time"),
            row(2, "self.hosted self-hosted run-time run.time"),
            row(3, "self-hosted run.time"),
        ])).unwrap();
        let words = &list.index().compounds;
        assert!(!words.contains_key("singleuse"));
        assert_eq!(&*words["selfhosted"], "self-hosted");
        assert_eq!(&*words["runtime"], "run.time");
    }

    #[test]
    fn compounds_and_words_are_read_once_per_span() {
        let mut seen = vec![];
        spans("self-hosted yt-dlp, node.js... v1.2 e.g. ça", |t, c, clean| seen.push((t, c, clean)));
        assert!(seen.contains(&("self-hosted", true, true)));
        assert!(seen.contains(&("yt-dlp", true, true)));
        assert!(seen.contains(&("node.js", true, true)));
        assert!(seen.contains(&("hosted", false, true)));
        // The filter still sees an ASCII word beside another script, but the vocabulary does not count it.
        assert!(seen.contains(&("a", false, false)));
    }
}
