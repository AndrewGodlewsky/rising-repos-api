//! The site's list of every repository ever on a board, `https://risingrepos.com/repos.tsv`, in format 1
//! (rising-repos-site#177).
//!
//! The list is about 2.2 MB of 11,000 lines, and it is read inside a request, whose CPU time Workers Paid bills past
//! what each month includes. So it is kept as the one text it was fetched as, and each repository is a set of places
//! in it, rather than ten small strings of its own: copying them took longer than the 10 ms of CPU that a request has
//! on the Workers Free plan, which the service was first written for.

use std::fmt;
use std::ops::Range;

/// The list's first line, in the one format this service reads.
pub const FORMAT_LINE: &str = "# rising-repos list, format 1";

/// The list's second line: the names of the fields of each line after it, in order.
pub const FIELDS: [&str; 7] = ["full_name", "language", "stars", "last_board_day", "last_rank", "history", "description"];

const CATALOGUE: &str = "# rising-repos catalogue, format 1";
const CATALOGUE_V2: &str = "# rising-repos catalogue, format 2";
/// Format 3 adds established repositories that were never on a board, and fields describing what each one is (#25).
pub const CATALOGUE_V3: &str = "# rising-repos catalogue, format 3";
/// Format 4 adds what each repository plugs into, needs and says of its own stage (rising-repos-site#659).
pub const CATALOGUE_V4: &str = "# rising-repos catalogue, format 4";
const EXTRA: &str = "github_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is";
const DATED: &str = "created_at\tstar_band";
/// The columns format 3 appends after format 2's, in order.
pub const ENRICHED: [&str; 8] =
    ["source", "archived", "readme_language", "kind", "platforms", "alternatives_to", "search_phrases", "how"];
/// The columns format 4 appends after format 3's, in order, each named as the summary's field it holds.
pub const ADOPTION: [&str; 12] = [
    "ai_addon",
    "ai_clients",
    "llm_providers",
    "integrates_with",
    "built_on",
    "requirements",
    "data_locality",
    "commercial_model",
    "paper_implementation",
    "maturity",
    "modalities",
    "audience",
];
/// Every value a format 3 `kind` may take, besides empty.
pub const KINDS: [&str; 12] = [
    "library",
    "cli",
    "self-hosted-app",
    "desktop-app",
    "mobile-app",
    "framework",
    "plugin-or-extension",
    "model-or-weights",
    "curated-list",
    "tutorial-or-book",
    "template",
    "other",
];

// Every value this service reads in each column of `ADOPTION`, as the site's contract for its summaries lists them. A
// column that holds a list keeps a bit for each, in this order.
pub const AI_ADDONS: [&str; 8] =
    ["mcp-server", "agent-skill", "skill-hub", "workflow", "agent-config", "assistant-addon", "assistant", "other"];
pub const AI_CLIENTS: [&str; 27] = [
    "claude-code",
    "claude-desktop",
    "claude-app",
    "codex",
    "cursor",
    "gemini-cli",
    "github-copilot",
    "windsurf",
    "chatgpt",
    "opencode",
    "cline",
    "roo-code",
    "zed",
    "vscode",
    "jetbrains",
    "aider",
    "continue",
    "goose",
    "amp",
    "kiro",
    "open-webui",
    "antigravity",
    "pi",
    "droid",
    "any-mcp-client",
    "any-skill-client",
    "other",
];
pub const LLM_PROVIDERS: [&str; 19] = [
    "openai",
    "anthropic",
    "google",
    "mistral",
    "deepseek",
    "xai",
    "groq",
    "aws-bedrock",
    "azure-openai",
    "google-vertex",
    "openrouter",
    "huggingface",
    "ollama",
    "llama-cpp",
    "vllm",
    "mlx",
    "local",
    "openai-compatible",
    "other",
];
pub const REQUIREMENTS: [&str; 4] = ["api-key", "paid-service", "gpu", "account"];
pub const LOCALITIES: [&str; 3] = ["local-only", "local-optional", "cloud-required"];
pub const COMMERCIAL_MODELS: [&str; 3] = ["open-core", "paid", "closed-source-free"];
pub const PAPERS: [&str; 2] = ["official", "reproduction"];
pub const MATURITIES: [&str; 6] = ["announced", "experimental", "beta", "stable", "unmaintained", "moved"];
pub const MODALITIES: [&str; 8] = ["text", "code", "image", "audio", "video", "3d", "documents", "embeddings"];
pub const AUDIENCES: [&str; 4] = ["developers", "end-users", "researchers", "administrators"];
const _: () = assert!(AI_CLIENTS.len() <= u32::BITS as usize && LLM_PROVIDERS.len() <= u32::BITS as usize);

/// The names `bits` holds of `of`, in its order.
pub fn named(of: &'static [&'static str], bits: u32) -> impl Iterator<Item = &'static str> {
    of.iter().enumerate().filter(move |(at, _)| bits & (1 << at) != 0).map(|(_, name)| *name)
}

/// What format 4 says a repository plugs into, needs and is ready for (rising-repos-site#659), all of it generated from
/// its README. Everything is empty for an older catalogue, and for a summary from before the pipeline wrote it.
#[derive(Debug, Default, PartialEq)]
pub struct Adoption {
    pub ai_addon: Option<&'static str>,
    pub ai_clients: u32,
    pub llm_providers: u32,
    /// Nothing when the summary does not say, and no bit set when it says the main use needs none of them.
    pub requirements: Option<u32>,
    pub data_locality: Option<&'static str>,
    pub commercial_model: Option<&'static str>,
    pub paper_implementation: Option<&'static str>,
    pub maturity: Option<&'static str>,
    pub inputs: u32,
    pub outputs: u32,
    pub audience: u32,
}

/// The most different values kept in `List::unread`, which is only for the log.
const UNREAD: usize = 20;

/// Reads the values of `ADOPTION`. The pipeline that writes the summaries may add a value before this service knows it,
/// and refusing the whole catalogue for one would stop every new board day from reaching the search. So a value that
/// is written as these are but is not known is left out of its repository and noted. Anything else is refused.
struct Reader<'a> {
    unread: &'a mut Vec<String>,
}

impl Reader<'_> {
    fn place(&mut self, value: &str, known: &'static [&'static str], column: &str) -> Result<Option<usize>, String> {
        let at = known.iter().position(|k| *k == value);
        if at.is_none() {
            let slug = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
            if value.is_empty() || value.len() > 40 || !value.bytes().all(slug) {
                return Err(format!("{column} is {value:?}"));
            }
            let note = format!("{column} {value}");
            if self.unread.len() < UNREAD && !self.unread.contains(&note) {
                self.unread.push(note);
            }
        }
        Ok(at)
    }

    fn one(&mut self, field: &str, known: &'static [&'static str], column: &str) -> Result<Option<&'static str>, String> {
        if field.is_empty() {
            return Ok(None);
        }
        Ok(self.place(field, known, column)?.map(|at| known[at]))
    }

    fn set(&mut self, values: &[String], known: &'static [&'static str], column: &str) -> Result<u32, String> {
        let mut bits = 0;
        for value in values {
            bits |= self.place(value, known, column)?.map_or(0, |at| 1 << at);
        }
        Ok(bits)
    }

    fn many(&mut self, field: &str, known: &'static [&'static str], column: &str) -> Result<u32, String> {
        self.set(&strings(field, column)?, known, column)
    }

    fn adoption(&mut self, fields: [&str; ADOPTION.len()]) -> Result<Adoption, String> {
        let [addon, clients, providers, _, _, needs, locality, commercial, paper, maturity, media, audience] = fields;
        let (mut inputs, mut outputs) = (0, 0);
        if !media.is_empty() {
            let wrong = "modalities is not a JSON object of two arrays, inputs and outputs";
            let found: std::collections::BTreeMap<String, Vec<String>> =
                serde_json::from_str(media).map_err(|_| wrong)?;
            let (Some(taken), Some(given), 2) = (found.get("inputs"), found.get("outputs"), found.len()) else {
                return Err(wrong.into());
            };
            inputs = self.set(taken, &MODALITIES, "modalities")?;
            outputs = self.set(given, &MODALITIES, "modalities")?;
        }
        Ok(Adoption {
            ai_addon: self.one(addon, &AI_ADDONS, "ai_addon")?,
            ai_clients: self.many(clients, &AI_CLIENTS, "ai_clients")?,
            llm_providers: self.many(providers, &LLM_PROVIDERS, "llm_providers")?,
            requirements: self.needs(needs)?,
            data_locality: self.one(locality, &LOCALITIES, "data_locality")?,
            commercial_model: self.one(commercial, &COMMERCIAL_MODELS, "commercial_model")?,
            paper_implementation: self.one(paper, &PAPERS, "paper_implementation")?,
            maturity: self.one(maturity, &MATURITIES, "maturity")?,
            inputs,
            outputs,
            audience: self.many(audience, &AUDIENCES, "audience")?,
        })
    }

    /// No requirement at all is a claim of its own, so it is made only by an empty list, and never by a list whose
    /// values this service left out.
    fn needs(&mut self, field: &str) -> Result<Option<u32>, String> {
        let values = strings(field, "requirements")?;
        let bits = self.set(&values, &REQUIREMENTS, "requirements")?;
        Ok((bits != 0 || (!field.is_empty() && values.is_empty())).then_some(bits))
    }
}

/// The catalogue adds these to a board record. The original list stays small for cards and exact searches (#505).
#[derive(Debug, PartialEq)]
pub struct Detail {
    pub id: u64,
    headline: Range<usize>,
    pub topics: Vec<String>,
    pub license: String,
    pub star_band: String,
    pub age_days: Option<u32>,
    pub pushed_at: String,
    pub gained: Option<i64>,
    pub forks: Option<u64>,
    summary: Range<usize>,
    /// Where `created_at` is, so that an established repository's age can be counted once the newest board day is known.
    created: Range<usize>,
    /// Format 3 only (#25): never on a board, and in the catalogue for its stars.
    pub established: bool,
    pub archived: Option<bool>,
    pub readme_language: String,
    pub kind: Option<&'static str>,
    /// Lowercased.
    pub platforms: Vec<String>,
    pub alternatives: Vec<String>,
    /// Where the search phrases are, and the products named in the two lists of format 4: only an answer that shows
    /// them reads them as strings of their own, which over the whole catalogue would take several MB of the isolate's
    /// 128 (rising-repos-site#659).
    phrases: Range<usize>,
    integrates_with: Range<usize>,
    built_on: Range<usize>,
    how: Range<usize>,
    pub adoption: Adoption,
    /// The generated and listed text a search reads, lowercased, in the order `retrieval::fields` splits: headline,
    /// topics, summary, alternatives, search phrases, how, and from format 4 on the products it integrates with and
    /// those it is built on, separated by tabs.
    pub keywords: String,
}

/// A JSON array of strings, which may also be written as nothing.
fn strings(field: &str, name: &str) -> Result<Vec<String>, String> {
    if field.is_empty() || field == "[]" {
        return Ok(Vec::new());
    }
    serde_json::from_str(field).map_err(|_| format!("{name} is not a JSON array of strings"))
}

impl Detail {
    fn parse(rest: &str, start: usize, format: u8, unread: &mut Vec<String>) -> Result<Self, String> {
        // The older catalogue may still be cached when Search adds the two new menus (#22), and format 3 may be
        // published before or after this service reads it (#25).
        let mut enriched = [""; ENRICHED.len()];
        let mut adopted = [""; ADOPTION.len()];
        let (details, created, band) = if format >= 2 {
            let later = enriched.len() * usize::from(format >= 3) + adopted.len() * usize::from(format >= 4);
            let mut pieces = rest.rsplitn(3 + later, '\t');
            if format >= 4 {
                for slot in adopted.iter_mut().rev() {
                    *slot = pieces.next().ok_or("missing format 4 fields")?;
                }
            }
            if format >= 3 {
                for slot in enriched.iter_mut().rev() {
                    *slot = pieces.next().ok_or("missing format 3 fields")?;
                }
            }
            let band = pieces.next().unwrap_or_default();
            let created = pieces.next().ok_or("missing creation time")?;
            (pieces.next().ok_or("missing catalogue details")?, created, band)
        } else {
            (rest, "", "")
        };
        let mut pieces = details.split('\t');
        let mut fields = [""; 8];
        for field in &mut fields {
            *field = pieces.next().ok_or("incomplete catalogue row")?;
        }
        if pieces.next().is_some() {
            return Err("incomplete catalogue row".into());
        }
        let [id, headline, groups, license, pushed, gained, forks, summary] = fields;
        let [source, archived, readme_language, kind, platforms, alternatives, phrases, how] = enriched;
        let established = match source {
            "established" => true,
            "board" => false,
            "" if format < 3 => false,
            other => return Err(format!("source is {other:?}, not board or established")),
        };
        let topics: Vec<String> = serde_json::from_str(groups).map_err(|_| "invalid topic names")?;
        // Lowercased, so that a facet counts `Linux` and `linux` as one platform.
        let mut platforms = strings(platforms, "platforms")?;
        for platform in &mut platforms {
            if platform.is_ascii() {
                platform.make_ascii_lowercase();
            } else {
                *platform = lowercase(platform);
            }
        }
        let alternatives = strings(alternatives, "alternatives_to")?;
        let [integrates, built] = [adopted[3], adopted[4]];
        // Where a piece of `rest` is in the list's text. An older format's missing column is empty and no piece of
        // it, and an empty place reads the same wherever it is.
        let place = |piece: &str| {
            if piece.is_empty() {
                return 0..0;
            }
            let at = start + (piece.as_ptr() as usize - rest.as_ptr() as usize);
            at..at + piece.len()
        };
        let adoption = Reader { unread }.adoption(adopted)?;
        // Reserve the whole row once, then lowercase each field directly into its place (#41). A single
        // non-ASCII field no longer makes every other field take the Unicode path.
        let searchable: [&str; 8] = [
            headline,
            &topics.join(" "),
            summary,
            &alternatives.join(" "),
            &strings(phrases, "search_phrases")?.join(" "),
            how,
            &strings(integrates, "integrates_with")?.join(" "),
            &strings(built, "built_on")?.join(" "),
        ];
        let searchable = &searchable[..if format >= 4 { 8 } else { 6 }];
        let size = searchable.iter().map(|field| field.len()).sum::<usize>() + searchable.len() - 1;
        let mut keywords = String::with_capacity(size);
        for (i, field) in searchable.iter().enumerate() {
            if i != 0 {
                keywords.push('\t');
            }
            lowercase_onto(&mut keywords, field);
        }
        let headline_at = start + id.len() + 1;
        let end = start + details.len();
        let created_at = end + 1;
        Ok(Self {
            id: id.parse().map_err(|_| "invalid GitHub id")?,
            headline: headline_at..headline_at + headline.len(),
            keywords,
            topics,
            license: license.to_string(),
            star_band: band.to_string(),
            age_days: None,
            pushed_at: pushed.to_string(),
            gained: (!gained.is_empty()).then(|| gained.parse()).transpose().map_err(|_| "invalid gain")?,
            forks: (!forks.is_empty()).then(|| forks.parse()).transpose().map_err(|_| "invalid forks")?,
            summary: end - summary.len()..end,
            created: created_at..created_at + created.len(),
            established,
            archived: match archived {
                "" => None,
                "1" => Some(true),
                "0" => Some(false),
                other => return Err(format!("archived is {other:?}, not 1, 0 or empty")),
            },
            readme_language: readme_language.to_string(),
            kind: match kind {
                "" => None,
                named => Some(*KINDS.iter().find(|k| **k == named).ok_or_else(|| format!("kind is {named:?}"))?),
            },
            platforms,
            alternatives,
            phrases: place(phrases),
            integrates_with: place(integrates),
            built_on: place(built),
            how: place(how),
            adoption,
        })
    }
}

/// The list, parsed: every repository in it, newest last board day first, then the better rank that day, and then
/// established repositories, which were never on a board, most stars first.
pub struct List {
    /// The catalogue's format, or 0 for the board list. Format 2 dates each repository (#22), format 3 may hold kinds,
    /// platforms, alternatives and established repositories (#25), and format 4 what each one plugs into and needs
    /// (rising-repos-site#659).
    pub format: u8,
    /// Values of format 4 that this service does not know and left out, as `ai_clients some-new-editor`, for the log.
    pub unread: Vec<String>,
    /// Only a catalogue read with the duplicate check can stand in for another set of parts (#34, #41).
    pub ids_checked: bool,
    text: String,
    /// Each repository's name and description, lowercased, one after another.
    lower: String,
    rows: Vec<Row>,
    /// Every board day any repository was on, once, oldest first: the day as a number, and where its text is. A
    /// search's `since` reads it, rather than every history (the final review of rising-repos-api#1).
    days: Vec<(u32, Range<usize>)>,
    /// The catalogue's vocabulary, built on the first intent search rather than in the parse, so that a parse and
    /// the exact search pay nothing for it (#24).
    index: std::cell::OnceCell<crate::retrieval::Index>,
}

/// Where a repository's fields are in the list's text, and its figures.
struct Row {
    detail: Option<Box<Detail>>,
    on_board: bool,
    full_name: Range<usize>,
    language: Range<usize>,
    stars: u64,
    last_board_day: Range<usize>,
    /// The day as a number, 20261126, so that the order compares numbers. 0 for an established repository.
    day: u32,
    last_rank: u32,
    best_rank: u32,
    appearances: usize,
    history: Range<usize>,
    description: Range<usize>,
    haystack: Range<usize>,
}

/// One repository of the list, as the list's text says it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repo<'a> {
    pub detail: Option<&'a Detail>,
    pub headline: &'a str,
    pub summary: &'a str,
    /// How the project works, generated, as format 3 publishes it, or empty.
    pub how: &'a str,
    pub phrases: Names<'a>,
    pub integrates_with: Names<'a>,
    pub built_on: Names<'a>,
    /// False for an established repository: its board day, ranks and history are empty, and never stand for one (#25).
    pub on_board: bool,
    pub full_name: &'a str,
    /// Empty when GitHub names no language.
    pub language: &'a str,
    pub stars: u64,
    pub last_board_day: &'a str,
    pub last_rank: u32,
    pub best_rank: u32,
    pub appearances: usize,
    /// Every board day it was on, with its rank there, oldest first.
    pub history: History<'a>,
    pub description: &'a str,
    /// The name and the description, lowercased, which a search's words are looked for in.
    pub haystack: &'a str,
}

/// A JSON array of names as the catalogue writes it, or nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Names<'a>(&'a str);

impl Names<'_> {
    /// Each name. `parse` has read them, so none is left out.
    pub fn list(self) -> Vec<String> {
        strings(self.0, "").unwrap_or_default()
    }
}

/// A repository's board days and its rank on each, as the list writes them: `2026-11-25:182,2026-11-26:221`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct History<'a>(&'a str);

impl<'a> History<'a> {
    /// Each board day and the rank that day, oldest first. `parse` has read every one, so none is left out.
    pub fn days(self) -> impl Iterator<Item = (&'a str, u32)> {
        self.0.split(',').filter_map(day_and_rank)
    }

    /// The best rank it reached, the lowest, and the first board day it reached it: a README's card says when the
    /// repository got there, so a later day at the same rank changes nothing (rising-repos-site#333).
    pub fn best(self) -> Option<(&'a str, u32)> {
        let mut best: Option<(&'a str, u32)> = None;
        for (day, rank) in self.days() {
            if best.is_none_or(|(_, kept)| rank < kept) {
                best = Some((day, rank));
            }
        }
        best
    }
}

/// What is wrong with the list, and on which line, counted from 1. When the catalogue came in parts, the line is
/// counted in the part named, counted from 1 in the manifest's order (#34).
#[derive(Debug, PartialEq)]
pub struct ListError {
    pub part: Option<usize>,
    pub line: usize,
    pub what: String,
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(part) = self.part {
            write!(f, "part {part}, ")?;
        }
        write!(f, "line {}: {}", self.line, self.what)
    }
}

/// The second line of a list in `format`, 0 for the board list and 1 to 4 for the catalogue.
pub fn header(format: u8) -> String {
    let mut header = FIELDS.join("\t");
    if format >= 1 {
        header.push('\t');
        header.push_str(EXTRA);
    }
    if format >= 2 {
        header.push('\t');
        header.push_str(DATED);
    }
    if format >= 3 {
        header.push('\t');
        header.push_str(&ENRICHED.join("\t"));
    }
    if format >= 4 {
        header.push('\t');
        header.push_str(&ADOPTION.join("\t"));
    }
    header
}

impl List {
    /// The list in `text`. A list in another format, or with a line this service cannot read, is refused whole, so
    /// that the caller keeps the list it held. A line may end in a carriage return, which is not read as part of it.
    pub fn parse(text: String) -> Result<List, ListError> {
        List::read(text, false)
    }

    /// The list in `text`, as `parse` reads it, also refusing a GitHub id that a row before it has. A catalogue joined
    /// from parts is read so, since no one part can see that another holds the same repository (#34).
    pub fn parse_unique(text: String) -> Result<List, ListError> {
        List::read(text, true)
    }

    fn read(text: String, unique: bool) -> Result<List, ListError> {
        let mut lines = Vec::new();
        let mut offset = 0;
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            let length = line.strip_suffix('\r').unwrap_or(line).len();
            lines.push(offset..offset + length);
            offset += line.len() + 1;
        }
        let refuse = |line: usize, what: String| ListError { part: None, line, what };
        let (catalogue, format) = match lines.first().map(|range| &text[range.clone()]) {
            Some(FORMAT_LINE) => (false, 0),
            Some(CATALOGUE) => (true, 1),
            Some(CATALOGUE_V2) => (true, 2),
            Some(CATALOGUE_V3) => (true, 3),
            Some(CATALOGUE_V4) => (true, 4),
            Some("") | None => return Err(refuse(1, "the list is empty".into())),
            Some(other) => return Err(refuse(1, format!("the list says {other:?}, and this service reads {FORMAT_LINE:?}"))),
        };
        if lines.get(1).map(|range| &text[range.clone()]) != Some(&header(format)) {
            return Err(refuse(2, "unexpected field names".into()));
        }
        let mut lower = String::with_capacity(text.len() / if catalogue { 4 } else { 2 });
        let mut rows = Vec::with_capacity(lines.len());
        let mut days = Vec::new();
        let mut ids = std::collections::HashSet::new();
        let mut unread = Vec::new();
        for (index, line) in lines.iter().enumerate().skip(2) {
            let mut base = line.clone();
            if catalogue {
                let at = text[line.clone()].match_indices('\t').nth(6).ok_or_else(|| refuse(index + 1, "short row".into()))?.0;
                base.end = base.start + at;
            }
            let start = base.end + 1;
            let detail = if catalogue {
                let row = Detail::parse(&text[start..line.end], start, format, &mut unread);
                Some(row.map_err(|what| refuse(index + 1, what))?)
            } else {
                None
            };
            if let Some(id) = detail.as_ref().map(|d| d.id).filter(|_| unique) {
                if !ids.insert(id) {
                    return Err(refuse(index + 1, format!("GitHub id {id} is on an earlier line")));
                }
            }
            let established = detail.as_ref().is_some_and(|d| d.established);
            let mut parsed =
                row(&text, base, established, &mut lower, &mut days).map_err(|what| refuse(index + 1, what))?;
            if let Some(mut detail) = detail {
                // An established repository has no board day, so its age is counted on the newest one, below.
                let day = &text[parsed.last_board_day.clone()];
                detail.age_days = crate::filters::age_days(&text[detail.created.clone()], day);
                parsed.detail = Some(Box::new(detail));
            }
            rows.push(parsed);
        }
        if let Some((_, newest)) = days.last() {
            for row in rows.iter_mut().filter(|row| !row.on_board) {
                if let Some(detail) = row.detail.as_mut() {
                    detail.age_days = crate::filters::age_days(&text[detail.created.clone()], &text[newest.clone()]);
                }
            }
        }
        rows.sort_by(|a, b| {
            let stars = || if a.on_board { std::cmp::Ordering::Equal } else { b.stars.cmp(&a.stars) };
            b.day.cmp(&a.day).then(a.last_rank.cmp(&b.last_rank)).then_with(stars)
        });
        Ok(List { format, unread, ids_checked: unique, text, lower, rows, days, index: Default::default() })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    #[cfg(test)]
    pub fn has_index(&self) -> bool {
        self.index.get().is_some()
    }

    /// The text the list was read from, giving up what was read from it.
    pub fn into_text(self) -> String {
        self.text
    }

    pub fn index(&self) -> &crate::retrieval::Index {
        self.index.get_or_init(|| crate::retrieval::Index::build(self))
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The repository at `at` in the order of `repos`, so that a search can skip a row without reading it.
    pub fn repo_at(&self, at: usize) -> Repo<'_> {
        self.repo(&self.rows[at])
    }

    /// The oldest of the newest `count` board days that any repository was on, or nothing when the list holds fewer.
    pub fn oldest_of_newest_days(&self, count: usize) -> Option<&str> {
        let place = self.days.len().checked_sub(count).filter(|_| count > 0)?;
        Some(&self.text[self.days[place].1.clone()])
    }

    /// Every repository, newest last board day first, then the better rank that day.
    pub fn repos(&self) -> impl Iterator<Item = Repo<'_>> {
        self.rows.iter().map(|row| self.repo(row))
    }

    fn repo<'a>(&'a self, row: &'a Row) -> Repo<'a> {
        let text = |range: &Range<usize>| &self.text[range.clone()];
        Repo {
            detail: row.detail.as_deref(),
            headline: row.detail.as_ref().map_or("", |d| text(&d.headline)),
            summary: row.detail.as_ref().map_or("", |d| text(&d.summary)),
            how: row.detail.as_ref().map_or("", |d| text(&d.how)),
            phrases: Names(row.detail.as_ref().map_or("", |d| text(&d.phrases))),
            integrates_with: Names(row.detail.as_ref().map_or("", |d| text(&d.integrates_with))),
            built_on: Names(row.detail.as_ref().map_or("", |d| text(&d.built_on))),
            on_board: row.on_board,
            full_name: text(&row.full_name),
            language: text(&row.language),
            stars: row.stars,
            last_board_day: text(&row.last_board_day),
            last_rank: row.last_rank,
            best_rank: row.best_rank,
            appearances: row.appearances,
            history: History(text(&row.history)),
            description: text(&row.description),
            haystack: &self.lower[row.haystack.clone()],
        }
    }
}

/// The row of the line at `line` in `text`, with its haystack written onto the end of `lower`, and each board day of
/// its history not yet in `days` put there in its place. An `established` row must leave its board fields empty.
fn row(
    text: &str,
    line: Range<usize>,
    established: bool,
    lower: &mut String,
    days: &mut Vec<(u32, Range<usize>)>,
) -> Result<Row, String> {
    let mut fields: [Range<usize>; 7] = Default::default();
    let mut count = 0;
    let mut start = line.start;
    for piece in text[line].split('\t') {
        if let Some(field) = fields.get_mut(count) {
            *field = start..start + piece.len();
        }
        start += piece.len() + 1;
        count += 1;
    }
    if count != FIELDS.len() {
        return Err(format!("{count} fields, and a line has {}", FIELDS.len()));
    }
    let [full_name, language, stars, last_board_day, last_rank, history, description] = fields;
    let field = |range: &Range<usize>| &text[range.clone()];
    let number = |name: &str, range: &Range<usize>| {
        field(range).parse::<u64>().map_err(|_| format!("{name} is {:?}, not a number", field(range)))
    };
    let stars = number("stars", &stars)?;
    let haystack_start = lower.len();
    lowercase_onto(lower, field(&full_name));
    lower.push(' ');
    lowercase_onto(lower, field(&description));
    let haystack = haystack_start..lower.len();
    if established {
        // Never on a board: nothing a board filter, order or link could mistake for a board day or rank (#25).
        if [&last_board_day, &last_rank, &history].iter().any(|range| !range.is_empty()) {
            return Err("an established repository has a board day, rank or history".into());
        }
        return Ok(Row {
            detail: None,
            on_board: false,
            full_name,
            language,
            stars,
            last_board_day,
            day: 0,
            last_rank: 0,
            best_rank: u32::MAX,
            appearances: 0,
            history,
            description,
            haystack,
        });
    }
    let rank = number("last_rank", &last_rank)?;
    let day = day_number(field(&last_board_day)).ok_or_else(|| format!("last_board_day is {:?}", field(&last_board_day)))?;
    let seen = field(&history);
    let mut at = history.start;
    // Save both facts while validating the history. Counting choices then needs no second read (#22).
    let mut best_rank = u32::MAX;
    let mut appearances = 0;
    for one in seen.split(',') {
        let (day, number, position) = day_and_rank(one)
            .and_then(|(day, position)| Some((day, day_number(day)?, position)))
            .ok_or_else(|| format!("history is {seen:?}, not board days and ranks"))?;
        best_rank = best_rank.min(position);
        appearances += 1;
        if let Err(place) = days.binary_search_by_key(&number, |(known, _)| *known) {
            days.insert(place, (number, at..at + day.len()));
        }
        at += one.len() + 1;
    }
    Ok(Row {
        detail: None,
        on_board: true,
        full_name,
        language,
        stars,
        last_board_day,
        day,
        last_rank: u32::try_from(rank).map_err(|_| format!("last_rank is {rank}"))?,
        best_rank,
        appearances,
        history,
        description,
        haystack,
    })
}

/// `text` lowercased onto the end of `out`, a character at a time, as a search's words are (`lowercase`).
pub fn lowercase_onto(out: &mut String, text: &str) {
    if text.is_ascii() {
        let start = out.len();
        out.push_str(text);
        out[start..].make_ascii_lowercase();
    } else {
        out.extend(text.chars().flat_map(char::to_lowercase));
    }
}

/// `text` lowercased a character at a time, as the list's haystacks are.
pub fn lowercase(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    lowercase_onto(&mut out, text);
    out
}

fn day_and_rank(seen: &str) -> Option<(&str, u32)> {
    let (day, rank) = seen.split_once(':')?;
    Some((day, rank.parse().ok()?)).filter(|_| day_number(day).is_some())
}

/// `2026-11-26` as 20261126, or nothing when the text is not a day written so.
fn day_number(day: &str) -> Option<u32> {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let mut number = 0;
    for (_, &byte) in bytes.iter().enumerate().filter(|(place, _)| *place != 4 && *place != 7) {
        if !byte.is_ascii_digit() {
            return None;
        }
        number = number * 10 + u32::from(byte - b'0');
    }
    Some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/repos.tsv");

    fn parse(text: &str) -> Result<List, ListError> {
        List::parse(text.to_string())
    }

    fn named<'a>(list: &'a List, full_name: &str) -> Repo<'a> {
        list.repos().find(|repo| repo.full_name == full_name).expect(full_name)
    }

    fn line_of(error: Result<List, ListError>) -> usize {
        error.err().expect("the list was refused").line
    }

    #[test]
    fn parses_format_1() {
        let list = parse(FIXTURE).unwrap();
        assert_eq!(list.len(), 5);
        let flask = named(&list, "pallets/flask");
        assert_eq!(
            (flask.full_name, flask.language, flask.stars, flask.last_board_day, flask.last_rank, flask.description),
            ("pallets/flask", "Python", 75297, "2026-11-26", 221, "The Python micro framework for building web applications.")
        );
        assert_eq!(flask.history.days().collect::<Vec<_>>(), [("2026-08-03", 1), ("2026-08-04", 5), ("2026-11-26", 221)]);
        assert_eq!(flask.haystack, "pallets/flask the python micro framework for building web applications.");
        let quoted = named(&list, "tinyorg/pdfquote");
        assert_eq!(quoted.language, "");
        assert_eq!(quoted.description, r#"A "fast" PDF reader, with no language GitHub could name."#);
        assert_eq!(named(&list, "newowner/renamed-tool").history.days().count(), 3);
    }

    #[test]
    fn the_haystack_is_lowercased_beyond_ascii() {
        let text = format!("{FIXTURE}Ünïcode/ÉTÉ\tRust\t5\t2026-11-26\t1\t2026-11-26:1\tÇA VA\n");
        assert_eq!(named(&parse(&text).unwrap(), "Ünïcode/ÉTÉ").haystack, "ünïcode/été ça va");
    }

    #[test]
    fn a_line_ending_in_a_carriage_return_is_read_as_without_it() {
        let crlf = parse(&FIXTURE.replace('\n', "\r\n")).unwrap();
        let lf = parse(FIXTURE).unwrap();
        assert!(crlf.repos().eq(lf.repos()));
    }

    #[test]
    fn refuses_another_format() {
        assert_eq!(line_of(parse(&FIXTURE.replacen("format 1", "format 2", 1))), 1);
        assert_eq!(line_of(parse("")), 1);
        assert_eq!(line_of(parse(&FIXTURE.replacen("full_name\tlanguage", "full_name\tlang", 1))), 2);
    }

    #[test]
    fn refuses_a_line_with_the_wrong_number_of_fields() {
        let error = parse(&format!("{FIXTURE}someone/thing\tRust\t5\n")).err().unwrap();
        assert_eq!(error.line, 8);
        assert!(error.to_string().starts_with("line 8: "), "{error}");
    }

    #[test]
    fn refuses_a_figure_a_day_or_a_history_it_cannot_read() {
        let line = |stars: &str, day: &str, history: &str| {
            format!("{FIXTURE}someone/thing\tRust\t{stars}\t{day}\t1\t{history}\tA thing.\n")
        };
        for bad in ["5x", "-1"] {
            assert_eq!(line_of(parse(&line(bad, "2026-11-26", "2026-11-26:1"))), 8, "stars {bad}");
        }
        for bad in ["26 November", "2026-11-2x", ""] {
            assert_eq!(line_of(parse(&line("5", bad, "2026-11-26:1"))), 8, "day {bad:?}");
        }
        for bad in ["", "2026-11-26", "2026-11-26:x", "2026-11-26:1,", "yesterday:1"] {
            assert_eq!(line_of(parse(&line("5", "2026-11-26", bad))), 8, "history {bad:?}");
        }
    }

    #[test]
    fn the_list_knows_the_oldest_of_its_newest_board_days() {
        let list = parse(FIXTURE).unwrap();
        // The fixture's board days, newest first: 26, 25, 20, 19 November; 2, 1 October; 4, 3 August.
        assert_eq!(list.oldest_of_newest_days(1), Some("2026-11-26"));
        assert_eq!(list.oldest_of_newest_days(3), Some("2026-11-20"));
        assert_eq!(list.oldest_of_newest_days(8), Some("2026-08-03"));
        assert_eq!(list.oldest_of_newest_days(9), None);
        assert_eq!(list.oldest_of_newest_days(0), None);
    }

    #[test]
    fn the_best_rank_is_the_lowest_and_the_day_it_was_first_reached() {
        let list = parse(FIXTURE).unwrap();
        assert_eq!(named(&list, "pallets/flask").history.best(), Some(("2026-08-03", 1)));
        assert_eq!(named(&list, "pdf-labs/PDF-Kit").history.best(), Some(("2026-11-26", 3)));
        assert_eq!(named(&list, "tinyorg/pdfquote").history.best(), Some(("2026-11-26", 12)));
    }

    #[test]
    fn a_tie_keeps_the_first_day() {
        let text = format!("{FIXTURE}someone/tied\tRust\t5\t2026-11-26\t4\t2026-11-19:4,2026-11-20:9,2026-11-26:4\tTied.\n");
        assert_eq!(named(&parse(&text).unwrap(), "someone/tied").history.best(), Some(("2026-11-19", 4)));
    }

    const V3: &str = "# rising-repos catalogue, format 3\nfull_name\tlanguage\tstars\tlast_board_day\tlast_rank\thistory\tdescription\tgithub_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is\tcreated_at\tstar_band\tsource\tarchived\treadme_language\tkind\tplatforms\talternatives_to\tsearch_phrases\thow\n";
    const BOARD: &str = "a/board\tRust\t900\t2026-11-26\t2\t2026-11-20:5,2026-11-26:2\tA board tool.\t1\tFast build runner\t[\"Dev > Build\"]\tMIT\t2026-11-25T10:00:00Z\t12\t3\tRuns builds.\t2024-01-01T00:00:00Z\t100–1k\tboard\t0\tEnglish\tcli\t[\"Linux\",\"macOS\"]\t[\"Make\"]\t[\"task runner\"]\tReads a YAML file.\n";
    const STAPLE: &str = "e/staple\tGo\t45000\t\t\t\tA staple.\t2\tBuild staple\t[\"Dev > Build\"]\tApache-2.0\t2026-11-01T00:00:00Z\t\t\tBuilds things.\t2025-11-26T00:00:00Z\t10k+\testablished\t1\t\tlibrary\t[]\t\t[]\t\n";
    const SMALLER: &str = "e/smaller\tC\t12000\t\t\t\tSmaller.\t3\t\t[]\t\t\t\t\t\t\t\testablished\t\t\t\t\t\t\t\n";

    #[test]
    fn parses_format_3_and_its_established_rows_without_board_figures() {
        let list = parse(&format!("{V3}{SMALLER}{STAPLE}{BOARD}")).unwrap();
        assert_eq!(list.format, 3);
        let order: Vec<&str> = list.repos().map(|repo| repo.full_name).collect();
        assert_eq!(order, ["a/board", "e/staple", "e/smaller"], "board rows first, then established ones by stars");
        let board = named(&list, "a/board");
        let detail = board.detail.unwrap();
        assert!(board.on_board && !detail.established);
        assert_eq!(
            (detail.kind, detail.archived, detail.readme_language.as_str()),
            (Some("cli"), Some(false), "English")
        );
        assert_eq!(detail.platforms, ["linux", "macos"]);
        assert_eq!(
            (detail.alternatives.as_slice(), board.phrases.list().as_slice()),
            (&["Make".to_string()][..], &["task runner".to_string()][..])
        );
        assert_eq!(board.how, "Reads a YAML file.");
        assert_eq!(board.summary, "Runs builds.");
        assert_eq!(
            detail.keywords,
            "fast build runner\tdev > build\truns builds.\tmake\ttask runner\treads a yaml file."
        );
        let staple = named(&list, "e/staple");
        let detail = staple.detail.unwrap();
        assert!(!staple.on_board && detail.established);
        assert_eq!((staple.last_board_day, staple.appearances, staple.best_rank), ("", 0, u32::MAX));
        assert_eq!((staple.history.days().count(), staple.history.best()), (0, None));
        assert_eq!(
            (detail.gained, detail.forks, detail.archived, detail.kind),
            (None, None, Some(true), Some("library"))
        );
        // Counted on the newest board day, as no board day of its own exists.
        assert_eq!(detail.age_days, Some(365));
        assert_eq!(named(&list, "e/smaller").detail.unwrap().kind, None);
        assert_eq!(list.oldest_of_newest_days(2), Some("2026-11-20"), "established rows add no board day");
    }

    #[test]
    fn format_3_refuses_a_value_outside_its_contract() {
        let bad = |from: &str, to: &str| BOARD.replacen(from, to, 1);
        for (row, why) in [
            (bad("\tboard\t", "\trising\t"), "unknown source"),
            (bad("\tcli\t", "\tapp\t"), "unknown kind"),
            (bad("\tboard\t0\t", "\tboard\tyes\t"), "archived"),
            (bad("[\"Linux\",\"macOS\"]", "Linux"), "platforms not JSON"),
            (bad("[\"Make\"]", "[1]"), "alternatives not strings"),
            (bad("\tboard\t", "\testablished\t"), "established with a board day"),
            (STAPLE.replacen("45000\t\t", "45000\t2026-11-26\t", 1), "established with a board day"),
            (STAPLE.replacen("\testablished\t", "\tboard\t", 1), "board row without a board day"),
            (STAPLE.replacen("\t\n", "\n", 1), "a column short"),
        ] {
            assert_eq!(line_of(parse(&format!("{V3}{BOARD}{row}"))), 4, "{why}");
        }
        let reordered = V3.replace("\tkind\tplatforms", "\tplatforms\tkind");
        assert_eq!(line_of(parse(&format!("{reordered}{BOARD}"))), 2);
        let without = V3
            .replace("\tsource\tarchived\treadme_language\tkind\tplatforms\talternatives_to\tsearch_phrases\thow", "");
        assert_eq!(line_of(parse(&without)), 2, "format 3 needs its eight columns");
        // The board list never holds an established row: its board fields must be read.
        assert_eq!(line_of(parse(&format!("{FIXTURE}e/staple\tGo\t45000\t\t\t\tA staple.\n"))), 8);
    }

    const V4: &str = "# rising-repos catalogue, format 4\nfull_name\tlanguage\tstars\tlast_board_day\tlast_rank\thistory\tdescription\tgithub_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is\tcreated_at\tstar_band\tsource\tarchived\treadme_language\tkind\tplatforms\talternatives_to\tsearch_phrases\thow\tai_addon\tai_clients\tllm_providers\tintegrates_with\tbuilt_on\trequirements\tdata_locality\tcommercial_model\tpaper_implementation\tmaturity\tmodalities\taudience\n";

    /// A format 3 `row` with format 4's twelve columns after it.
    fn adopting(row: &str, columns: [&str; 12]) -> String {
        format!("{}\t{}\n", row.trim_end_matches('\n'), columns.join("\t"))
    }

    const FULL: [&str; 12] = [
        "mcp-server",
        r#"["cursor","claude-code"]"#,
        r#"["ollama"]"#,
        r#"["GitHub","VS Code"]"#,
        r#"["FFmpeg"]"#,
        r#"["api-key"]"#,
        "local-optional",
        "open-core",
        "official",
        "beta",
        r#"{"inputs":["text","image"],"outputs":["code"]}"#,
        r#"["developers"]"#,
    ];

    #[test]
    fn parses_format_4_and_what_each_repository_plugs_into_and_needs() {
        let list = parse(&format!("{V4}{}{}", adopting(BOARD, FULL), adopting(STAPLE, [""; 12]))).unwrap();
        assert_eq!(list.format, 4);
        let board = named(&list, "a/board");
        let detail = board.detail.unwrap();
        let found = &detail.adoption;
        assert_eq!(
            (found.ai_addon, found.data_locality, found.commercial_model, found.paper_implementation, found.maturity),
            (Some("mcp-server"), Some("local-optional"), Some("open-core"), Some("official"), Some("beta"))
        );
        let names = |of, bits| super::named(of, bits).collect::<Vec<_>>();
        assert_eq!(names(&AI_CLIENTS, found.ai_clients), ["claude-code", "cursor"], "in the contract's order");
        assert_eq!(names(&LLM_PROVIDERS, found.llm_providers), ["ollama"]);
        assert_eq!(names(&REQUIREMENTS, found.requirements.unwrap()), ["api-key"]);
        assert_eq!((names(&MODALITIES, found.inputs), names(&MODALITIES, found.outputs)), (vec!["text", "image"], vec!["code"]));
        assert_eq!(names(&AUDIENCES, found.audience), ["developers"]);
        assert_eq!((board.integrates_with.list(), board.built_on.list()), (vec!["GitHub".into(), "VS Code".into()], vec!["FFmpeg".to_string()]));
        assert!(detail.keywords.ends_with("\treads a yaml file.\tgithub vs code\tffmpeg"), "{}", detail.keywords);
        // The columns of format 3 are read where they were.
        assert_eq!((board.how, board.summary, detail.kind), ("Reads a YAML file.", "Runs builds.", Some("cli")));
        assert_eq!(named(&list, "e/staple").detail.unwrap().adoption, Adoption::default(), "an older summary leaves them empty");
        assert!(list.unread.is_empty());
    }

    #[test]
    fn empty_and_unicode_fields_keep_their_places_in_the_search_text() {
        let row = BOARD.replace("Fast build runner", "İSTANBUL ΣΣ")
            .replace("macOS", "ÜNIX")
            .replace(r#"["Dev > Build"]"#, "[]")
            .replace(r#"["task runner"]"#, r#"["One","Two"]"#);
        let mut columns = FULL;
        columns[3] = "[]";
        let list = parse(&format!("{V4}{}", adopting(&row, columns))).unwrap();
        let detail = named(&list, "a/board").detail.unwrap();
        assert_eq!(detail.platforms, ["linux", "ünix"]);
        assert_eq!(detail.keywords, "i\u{307}stanbul σσ\t\truns builds.\tmake\tone two\treads a yaml file.\t\tffmpeg");
    }

    #[test]
    fn a_catalogue_row_still_requires_exactly_eight_detail_fields() {
        for row in [BOARD.replace("\tRuns builds.", ""), BOARD.replace("Runs builds.", "Runs builds.\textra")] {
            assert_eq!(line_of(parse(&format!("{V3}{row}"))), 3);
        }
    }

    #[test]
    fn an_empty_list_of_requirements_says_none_and_an_empty_column_says_nothing() {
        let needs = |field: &str| {
            let mut columns = [""; 12];
            columns[5] = field;
            let list = parse(&format!("{V4}{}", adopting(BOARD, columns))).unwrap();
            let found = named(&list, "a/board").detail.unwrap().adoption.requirements;
            found
        };
        assert_eq!(needs(""), None);
        assert_eq!(needs("[]"), Some(0));
        assert_eq!(needs(r#"["gpu"]"#), Some(0b100));
        assert_eq!(needs(r#"["a-new-need"]"#), None, "a need this service cannot name is never read as no need");
    }

    #[test]
    fn a_value_the_pipeline_adds_later_is_left_out_and_noted_and_the_catalogue_is_still_read() {
        let mut columns = FULL;
        columns[0] = "robot-hand";
        columns[1] = r#"["codex","some-new-editor"]"#;
        let list = parse(&format!("{V4}{}", adopting(BOARD, columns))).unwrap();
        let found = &named(&list, "a/board").detail.unwrap().adoption;
        assert_eq!(found.ai_addon, None);
        assert_eq!(super::named(&AI_CLIENTS, found.ai_clients).collect::<Vec<_>>(), ["codex"]);
        assert_eq!(list.unread, ["ai_addon robot-hand", "ai_clients some-new-editor"]);
    }

    #[test]
    fn format_4_refuses_a_column_that_is_not_written_as_its_contract_says() {
        for (at, bad) in [
            (0, "MCP server"),
            (1, "cursor"),
            (1, "[1]"),
            (1, r#"["Cursor!"]"#),
            (3, "GitHub"),
            (5, r#"[""]"#),
            (9, r#"["beta"]"#),
            (10, r#"["text"]"#),
            (10, r#"{"inputs":["text"]}"#),
            (10, r#"{"inputs":[],"outputs":[],"other":[]}"#),
        ] {
            let mut columns = FULL;
            columns[at] = bad;
            let text = format!("{V4}{}{}", adopting(BOARD, FULL), adopting(BOARD, columns));
            assert_eq!(line_of(parse(&text)), 4, "{} {bad}", ADOPTION[at]);
        }
        assert_eq!(line_of(parse(&format!("{V4}{BOARD}"))), 3, "a format 3 row under a format 4 header");
        assert_eq!(line_of(parse(&format!("{V3}{}", adopting(BOARD, FULL)))), 3, "a format 4 row under a format 3 header");
        assert_eq!(line_of(parse(&V4.replacen("format 4", "format 3", 1))), 2);
        assert_eq!(line_of(parse(&V4.replacen("format 4", "format 5", 1))), 1);
    }

    #[test]
    fn sorts_newest_board_day_then_rank() {
        let list = parse(FIXTURE).unwrap();
        let order: Vec<&str> = list.repos().map(|repo| repo.full_name).collect();
        assert_eq!(
            order,
            ["pdf-labs/PDF-Kit", "tinyorg/pdfquote", "pallets/flask", "newowner/renamed-tool", "acme/old-days"]
        );
    }
}
