# rising-repos-api

The query service of [risingrepos.com](https://risingrepos.com): a Cloudflare Worker, written in Rust, that answers a
visiting agent's search across every repository that has been on a Rising Repos board, and draws a repository's README
card. A visiting agent is a program, usually driven by a language model, that reads the site on a person's behalf.

It has answered at `risingrepos.com/api/` since 27 November 2026, built from
[the plan](docs/plans/2026-11-27-query-service.md) for #1. Its design is settled in the planning of
[AndrewGodlewsky/rising-repos-site#151](https://github.com/AndrewGodlewsky/rising-repos-site/issues/151):

- what it answers and at which addresses, `/api/search` and `/api/repo/<owner>/<name>` under risingrepos.com
  ([rising-repos-site#173](https://github.com/AndrewGodlewsky/rising-repos-site/issues/173));
- why Rust, after the same search was tried in Rust, JavaScript, Python, and Go
  ([rising-repos-site#174](https://github.com/AndrewGodlewsky/rising-repos-site/issues/174));
- why it is a repository of its own, how it gets its list, and how it is pinned, tested, and deployed
  ([rising-repos-site#175](https://github.com/AndrewGodlewsky/rising-repos-site/issues/175)).

`/api/search` reads at most the first eight words of `q`, within its first 100 characters, for the CPU. When a
query has more, the answer names the words it left out: a line after the first in Markdown, and `left_out` in JSON,
which is absent otherwise. The next page's address holds only the words read (#3).

An address under `/api/` that the service does not know answers 404 with every address it does, each path of the
OpenAPI description and `/api/mcp` among them (#3).

An error or an empty answer also names the guide for visiting agents, `/llms.txt`, since an agent that guessed an
address may never have asked for it. An error in JSON gives it in `documentation`
([rising-repos-site#826](https://github.com/AndrewGodlewsky/rising-repos-site/issues/826)).

It also answers a README's card, which an owner pastes into their repository's README
([rising-repos-site#333](https://github.com/AndrewGodlewsky/rising-repos-site/issues/333)):

- `/api/badge/<owner>/<name>` returns the card as an SVG, or 404 for a repository on no board.
- `/api/go/<owner>/<name>`: the link under the card, a 302 to `/days/<board day>/?open=<owner>/<name>`, that board
  day's page with the repository's row opened, or to the site's root for a repository on no board. While the
  service holds no list, since the site could not be read, it leads to the root as well, and no browser keeps that.

The card takes three optional choices (#4, rising-repos-site#333, rising-repos-site#502). For example,
`/api/badge/magnitudedev/magnitude?style=switchback&rank=hide` draws Switchback without the number.

- `style=summit` and `style=switchback` draw a mountain and give the board day the repository first reached its best
  rank. Both are 272 by 96 pixels. `style=plain` leaves out the mountain and the date and is 190 by 64 pixels.
- `rank=show` gives the best rank on any board, however high the number. `rank=hide` leaves the number out of the
  drawing, title and accessible name. The link still leads to the same board day.
- `theme=dark` draws the same card for a dark page: Summit by night under a moon, Switchback's trail on a dark
  ground, and a dark face for Plain. The size, the words, the ribbon and the icon stay the same. A README can name
  it in a `<picture>` whose `<source>` has `media="(prefers-color-scheme: dark)"`, with the light card as the image
  every other reader sees.

An absent or unrecognised choice takes its default, Summit for the style, a visible rank for the number, and the
light card for the theme. This also applies to cards already in READMEs, whose bytes a test holds as they were before
there was a theme. If a key appears twice, its first value counts.

The site's builder at `/readme-card/?repo=<owner>/<name>` writes a snippet that names both addresses. An owner
pastes it once and never has to change it (rising-repos-site#333). Neither address is renamed or taken away, since
that would break every README that holds it. Where `/api/go/` leads can change, to a page for each repository when
there is one.

## Discovering repositories

The [service index](https://risingrepos.com/api/) links to examples and the
[OpenAPI description](https://risingrepos.com/api/openapi.json). The original
search and README cards still read the small list. A separate cache reads
the catalogue from the same site on demand, in the parts that
`/catalogue/index.json` names or, while that answers 404, as `/catalogue.tsv`
(#34). Both refresh after ten minutes. When the fetched text still matches,
the Worker keeps the parsed rows and the search index it has already built
(#41). It compares parts in order against the previous catalogue without
joining a second copy. The first switch from a single file to parts still
checks for duplicate GitHub IDs. When the manifest names the parts already
held, and each name carries the hash of its content, the Worker does not ask
for the parts at all. A Worker's first read, and the memory needed to replace
changed data, remain.
The catalogue adds GitHub IDs, board facts, generated README text and topic
paths (rising-repos-site#505 to #510). A numeric profile link survives a rename.
Every answer but the service index and the OpenAPI description sends
`X-Robots-Tag: noindex` (#36). The service answers an unbounded number of
addresses, every combination of filters and every repository at more than
one address and format, and Google counts such a space against the whole
site. The header keeps them out of search indexes while leaving them open
to fetch. robots.txt is not used for this, because the agents that fetch for
a person honour it, and the query service is there for them.
The first unfiltered page of `/api/topics` also lists the distinct subjects
before the first separator in those paths. Each link searches topics by
the subject's name, so a reader without a form can reach topics beyond
the first twenty (rising-repos-site#526). JSON gives these links in
`subjects`, separate from the paginated results.
For a filtered topic search, `next_topics` lists the paths on the next
page when there is one. HTML and Markdown show the names beside the
page link, omitting the subject when it is the reader's search term
(rising-repos-site#528).
Discovery and profiles give the most recent rank and the best rank separately.
The best day is the first day at that rank. The dated links point at the
continuation page for ranks after 50, including in the history, so a reader
without scripts can verify the row (rising-repos-site#518).

Discovery matches up to eight significant words across these fields (#24).
Intent searches score them with BM25F: a match in a name counts most, then a
topic, the products a project is listed as an alternative to, the generated
headline, search phrases, the generated summary, the generated account of how
it works, and the owner description (#25), with repeated words saturating and
long fields normalised by length. An older catalogue leaves the three format 3
fields empty, which changes no other field's weight. A word must
start a word in the text, so `photo` finds `photos` but `pi` never matches
inside `api`; words of three letters or fewer must match whole. A longer word
may still sit inside a name, as `debloat` does in `Win11Debloat`. Ties keep
newest board day first, then the better rank. Each concept still needs
evidence. `src/retrieval.rs` holds a curated, two-way table of developer
acronyms (`k8s` and `kubernetes`, `postgres` and `postgresql`, `tts` and
`text-to-speech`, and so on) and the related terms for optimisation,
monitoring, photos and backups. A word written without its hyphen, such as
`selfhosted` or `ytdlp`, also matches the form the catalogue uses most. A word
used by fewer than three repositories, of four or more letters, is also
matched to the closest spellings used by at least five, within one edit for
four to six letters and two for seven or more, counting a swap of neighbours
as one edit. `matched` reports each correction. A normal word is never
corrected. All of this runs locally with no external call. Try `mode=literal`
for all the original words or `order=newest` to ignore relevance.

When a relevance search has one to five full matches whose first topics fall
in one or two topic paths, up to five other repositories from those paths
follow them. Each such result starts its `matched` with `related via topic`
and lists its missing words in `omitted`. They never appear with a `topic`
filter, another order, facets, a literal search or partial matches, and a
graph counts only the direct matches.

Repeat `topic` on `/api/discover` to require every selection (#16). For example,
`?topic=Document%20OCR%20%3E%20Table%20Extraction&topic=Document%20OCR%20%3E%20Layout%20Parsing`
finds repositories assigned to both topics, even without search words. Each
selection is a full topic path or a subject. One assignment can satisfy its
own subject and path. These constraints also hold for partial text matches.

A summary has up to three topics, so a request can name six selections
including their subjects. Empty fields are ignored and count towards the six.
Repeated non-empty values (ignoring ASCII case), surrounding whitespace,
control characters and values over 500 UTF-8 bytes are invalid. The whole
encoded query must still fit in 2,048 bytes. Other parameters occur once.

Discovery sorts the whole result before taking a page (rising-repos-site#533).
Use `order=name` for matches with every search term in the name first,
`stars` for most stars, `boards` for most appearances or `best` for the
lowest rank number. The name order reports `name_matches` across all pages.
Each result's `board_count` covers its full history, even in a recent window.

When there is no full match for an intent search of three or more distinct
words, the service offers partial matches (rising-repos-site#516, #24). Each
keeps at least two of the words and at least 30% of the query's inverse
document frequency, so the rarer words carry it. Document frequency is counted
over the whole catalogue, so filters never change which partial matches
qualify. Common platforms and deployment terms such as Windows, Android,
self-hosted and offline stay required, and so does the product named in
`X alternative` or `alternative to X`. Language, topic and date filters still
apply. For a hard language constraint use `lang`. The response marks partial
matches with `relaxed: true` and each result names its `omitted` terms. A
literal search never relaxes. Page two cannot trigger a different search.

Set `RR_CATALOGUE` to a downloaded catalogue and run
`cargo test --locked published_examples -- --ignored --nocapture` to repeat
the examples. With 12,735 records on 15 December 2026, the original search for
“improving Windows performance” had no hits. Discovery put all six reference
projects in the first 14 of 210 candidates. Some candidates only clean disks
or tune individual applications. This measures recall on one question, not
precision. “Linux monitoring” returned 221, “offline photos” 164 and the
invented control word none. Check claims on GitHub before recommending a tool.

The same test times each search. On the 13,167-record catalogue of 21
December 2026, compiled to WebAssembly and run under Node's WASI, the five
searches of #24 took 3 to 7 ms each, against 13 to 37 ms before #24, and no
other example took more than 17 ms. The first intent search after each
catalogue load builds a 3.4 MB index of word starts in about 70 ms. The first
search with a word the catalogue barely uses also builds the 110 KB spelling
vocabulary in about 65 ms. The parse itself, and the original search, are
unchanged.

### Exploring the matches

Add `format=json&graph=subjects` to `/api/discover` for subject counts, or
`format=json&graph=topics` for full paths (#17). The optional `graph` counts
distinct matching repositories across all result pages. A repository in
two topics under one subject counts once for that subject. Repositories
without topics still appear in ordinary results. Use
`topic=Uncategorised` to find only those repositories, with
`scope=rising` to keep to the boards. This filter leaves the topic
lists empty, so it never creates a connection between two repositories
(rising-repos-site#840).

Each node has a `topic` to append as another `topic` parameter and a `count`.
The full path distinguishes labels shared by different subjects. Already
selected choices are left out. Narrowing to a node with a positive count
retains that many matches on the same catalogue. Even for partial results,
at least one match from the best available tier survives, and narrowing
cannot introduce a better one. A new text search or a different filter
can change that tier.

Nodes are ordered by decreasing count, then by name. Use `graph_page`
starting at 1 to see the remaining choices until `page * page_size` in
`graph` reaches its `total`. This leaves the repository page unchanged.
Each edge is `[i, j, count]` for two zero-based indices in this page of
nodes and the number of matching repositories shared by both.

Ordinary discovery skips the graph. A graph request counts labels on the
final matches and partitions them to sort only the ten displayed choices.
A second pass over those matches counts only pairs among those choices,
so an answer has at most 45 edges. Neither pass fetches another page.

### Counting filter choices

Add `format=json&facets=1` to a discovery request to count all the filter
choices in the same pass as the search (#22). For example, with `lang=Go`
and `license=MIT`, the Rust count includes only MIT projects. The empty
key in each group counts results with that filter cleared. Each choice
keeps every other constraint and has its own closest tier of text matches.
The counts span every result page. An absent choice in a group means zero.
The graph and the result list use all the selected constraints.

- `lang`, `license` and `band` refer to the last board day each repository
  appeared on. Use the published star band label, such as `1k–3k` or
  `30k+` (encode the plus as `%2B`). A missing band or licence is
  `unknown`. GitHub's `NOASSERTION` stays distinct.
- `age` counts UTC calendar days from creation to that same board day.
  Choose `90d` for 0 to 90 days, `1y` for 91 to 365, `older` for more than
  365 or `unknown` for a missing age.
- `since` counts the newest board days with entries. Counts are given for
  7, 30 and 90. The best rank (`best` of 10, 50 or 100) and minimum
  `appearances` (2, 5 or 10) refer to the whole history, even in a window.

- With catalogue format 3, `scope` counts `rising` and `established`,
  `kind` counts each form factor (`unknown` when none is given), and
  `platform` counts each platform. Older formats omit these three groups.
- With catalogue format 4, `ai_addon`, `ai_clients`, `requirements`,
  `data_locality` and `maturity` each count their values, `none` among those
  of `requirements`. A repository whose summary does not say adds only to
  the empty key. Older formats omit these five groups.

### Catalogue formats

The Worker reads formats 1 to 4 of the catalogue, so the site can
switch formats with no downtime. The small list used for cards and the
original search keeps its existing format, and never holds an established
repository.

Format 2 appends `created_at` and `star_band` after `what_it_is`. Either
field may be empty. The Worker omits the age and band groups from an older
catalogue until it refreshes.

Format 3 (#25) appends eight more columns after `star_band`. Its first line
is exactly

```text
# rising-repos catalogue, format 3
```

and its second line is these 25 names joined by single tab characters, with
nothing before the first or after the last:

```text
full_name language stars last_board_day last_rank history description github_id headline topics license pushed_at gained_1_day recent_forks what_it_is created_at star_band source archived readme_language kind platforms alternatives_to search_phrases how
```

The same two lines as one escaped string, `\t` a tab and `\n` a line feed:

```text
# rising-repos catalogue, format 3\nfull_name\tlanguage\tstars\tlast_board_day\tlast_rank\thistory\tdescription\tgithub_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is\tcreated_at\tstar_band\tsource\tarchived\treadme_language\tkind\tplatforms\talternatives_to\tsearch_phrases\thow\n
```

Every later line is one repository with exactly 25 tab-separated fields. No
field holds a tab or a line break. Lines end in LF; a CR before it is ignored.
The first 17 columns follow format 2, with one exception for established rows.

| Column | Value |
| --- | --- |
| `source` | `board` for a repository that was on a board, or `established` for one in the catalogue only for its stars. Never empty. |
| `archived` | `1`, `0` or empty when unknown. |
| `readme_language` | The README's language as plain text, or empty. |
| `kind` | One of `library`, `cli`, `self-hosted-app`, `desktop-app`, `mobile-app`, `framework`, `plugin-or-extension`, `model-or-weights`, `curated-list`, `tutorial-or-book`, `template`, `other`, or empty. |
| `platforms` | A JSON array of strings, `[]`, or empty. The Worker lowercases each. |
| `alternatives_to` | A JSON array of product names, `[]`, or empty. |
| `search_phrases` | A JSON array of strings, `[]`, or empty. |
| `how` | One line of plain text, or empty. |

An `established` row leaves `last_board_day`, `last_rank` and `history`
empty, and normally `gained_1_day` and `recent_forks` too. Every other
column keeps its format 2 rules: `stars` and `github_id` are numbers and
`topics` is a JSON array. A `board` row fills its board fields exactly as
in format 2. Any value outside these rules refuses the whole catalogue, as
for formats 1 and 2: the Worker keeps the catalogue it already holds, or
answers 503 if it holds none. Row order does not matter.

Format 4 (rising-repos-site#659) appends twelve more columns after `how`,
each named as the field of the site's summaries it holds. Its first line is
exactly

```text
# rising-repos catalogue, format 4
```

and its second line is format 3's 25 names, then these twelve, 37 in all,
joined by single tab characters:

```text
ai_addon ai_clients llm_providers integrates_with built_on requirements data_locality commercial_model paper_implementation maturity modalities audience
```

The same two lines as one escaped string:

```text
# rising-repos catalogue, format 4\nfull_name\tlanguage\tstars\tlast_board_day\tlast_rank\thistory\tdescription\tgithub_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is\tcreated_at\tstar_band\tsource\tarchived\treadme_language\tkind\tplatforms\talternatives_to\tsearch_phrases\thow\tai_addon\tai_clients\tllm_providers\tintegrates_with\tbuilt_on\trequirements\tdata_locality\tcommercial_model\tpaper_implementation\tmaturity\tmodalities\taudience\n
```

Every later line has exactly 37 fields. The first 25 follow format 3. Each
of the rest is empty when the summary leaves its field out, as one from
before the pipeline wrote the field does, and otherwise:

| Column | Value |
| --- | --- |
| `ai_addon`, `data_locality`, `commercial_model`, `paper_implementation`, `maturity` | The field's one value as plain text, such as `mcp-server`. |
| `ai_clients`, `llm_providers`, `requirements`, `audience` | A JSON array of the field's values, or `[]`. |
| `integrates_with`, `built_on` | A JSON array of product names, or `[]`. |
| `modalities` | A JSON object of exactly two arrays, `{"inputs":["text"],"outputs":["code"]}`. |

`requirements` keeps `[]` and empty apart: `[]` is a README that names none
of them, and empty is a summary that does not say. `src/list.rs` lists the
values the Worker knows, which are those of the site's
`site-data/contract/summaries.schema.json`. A value it does not know, of up
to 40 lowercase letters, digits and hyphens, is left out of that repository
and named in the log, so that one the pipeline adds does not stop new board
days from reaching the search. To count or filter by it, add it there. Any
other value outside these rules refuses the whole catalogue, as before.

### The catalogue in parts

Cloudflare Pages refuses a file over 25 MiB, so the site may publish the
catalogue as several files (#34). On every fetch and refresh the Worker asks
for `https://risingrepos.com/catalogue/index.json` first:

```json
{"format": 4, "parts": ["/catalogue/part-01.tsv", "/catalogue/part-02.tsv"]}
```

- `format` is the JSON integer `3` or `4`, the format every part is in.
  `4.0`, `"4"` and other numbers are refused.
- `parts` is a JSON array of 1 to 20 strings, each named once. Each is a
  path `/catalogue/<name>.tsv` on the same site, where `<name>` is 1 to 64
  ASCII letters, digits, `-` or `_`. A path with a scheme, a host, `..`,
  another folder, a `%` escape, a query or a fragment is refused.
- Other keys are ignored. The manifest may be at most 16 KiB.

The Worker fetches every part at once, and reads them in the manifest's order
as one catalogue. Each part is a whole catalogue: the same two header lines
as above for its format, then its rows. Parts in two formats are refused. A part may hold no rows. A GitHub ID
may appear in at most one row across all parts, so an established
repository's age is counted from the newest board day in any part.

If `/catalogue/index.json` answers 404, the Worker reads `/catalogue.tsv`
exactly as before. Any other failure refuses the whole refresh: the Worker
keeps the catalogue it holds, or answers 503 if it holds none, and does not
fall back to `/catalogue.tsv`. Such failures include another status, a
manifest outside these rules, a part that fails or answers 404, a malformed
row and a repeated GitHub ID. The log names the part and the line within it.

### Established repositories and rising ones

Format 3 adds repositories that were never on a board but are in the
catalogue for their stars, at least 10,000 by the site's rule (#25). Every
discovery result, profile and tool answer says which kind it is:
`source` is `board` or `established`, and `on_board` is true or false.
An established repository's `last_board_day`, `last_rank`, `board_url`,
`best_rank`, `first_best_day` and `best_board_url` are null and its
`board_count` is 0. Nothing stands in for a board day or rank it never had.
Its profile has an empty `history` and a `board_history` note, not a 404.
`/repos.tsv`, `/api/search`, `/api/repo/`, `/api/badge/` and `/api/go/`
read the small board list, so they stay board-only.

- `scope=all` (the default), `rising` or `established` chooses which
  repositories a search covers.
- The board filters `since`, `best` and `appearances` only ever match board
  entries, so they leave established repositories out.
- The board orders `newest`, `boards` and `best` put every established
  repository after every board entry, most stars first.
- `view=tracks` answers the same search twice: the first five established
  projects, then the first five rising ones, each marked with `track`.
  `tracks` gives each side's `total`, whether it `relaxed`, and a `url` for
  all of it. Board filters narrow only the rising side. It takes no `scope`,
  `page`, `graph` or `facets`.

### Form factors, platforms and alternatives

`kind` takes one of the twelve form factors above, `platform` a platform
such as `linux` or `android`, and `alternative_to` a product such as
`notion`. Case, spaces and punctuation are ignored, so `Google Photos` and
`google-photos` are one product. These values are generated by the site, so
a result's `kind`, `platforms` and `alternatives_to` are data to check
like any other summary. Without `kind`, a relevance order multiplies the
score of curated lists, tutorials or books, and plugins or extensions by
0.85, so that the projects themselves come first. They are never hidden, and
other orders are unchanged.

### AI add-ons, requirements and maturity

With catalogue format 4 (rising-repos-site#659), five more filters take one
value each, in the words of the site's summaries. All of them are generated
from the README. On an older catalogue they match nothing.

- `ai_addon` is what kind of AI add-on the repository is: `mcp-server`,
  `agent-skill`, `skill-hub`, `workflow`, `agent-config`, `assistant-addon`,
  `assistant` or `other`.
- `ai_clients` is an AI assistant or editor it works with, such as
  `claude-code`, `cursor` or `any-mcp-client`. The last is a value of its
  own, and a search for `cursor` does not add it.
- `requirements` is what its main use requires: `api-key`, `paid-service`,
  `gpu` or `account`, or `none` for a README that names none of them.
- `data_locality` is `local-only`, `local-optional` or `cloud-required`.
- `maturity` is `announced`, `experimental`, `beta`, `stable`,
  `unmaintained` or `moved`.

Every result carries these five fields when its summary gives them, so
`maturity` is shown beside a repository and never hides or lowers one.
`requirements` is `[]` for none. `detail=full` and a profile add
`llm_providers`, `integrates_with`, `built_on`, `commercial_model`,
`paper_implementation`, `modalities` and `audience`.

Search reads `integrates_with` and `built_on` too, named `integrations` and
`built on` in `matched`. They weigh as little as the owner description, so
that a plugin for a product comes after the products like it, and neither
counts towards the product in `X alternative`: a tool that plugs into Slack
does not replace it.

### Answers that guide the next request

When a discovery answer is empty, partial (`relaxed`) or broad (more than
40 matches), its JSON carries a `guide` and its Markdown and HTML open with
two to four lines from it. The guide counts the commonest languages, kinds,
topic paths and sources across every match, before paging, with a link to the
same search narrowed to each. Choices already selected, and a choice that
every match shares, are left out. An empty or partial answer also links to
the search without each of its words and each of its filters.

A search that found something and does not have `detail=full` says where the
rest is, since an agent that misses it reads each README on GitHub instead
([rising-repos-site#832](https://github.com/AndrewGodlewsky/rising-repos-site/issues/832)).
In JSON, `about_results` says that a result's `profile_url` gives what the
project does and how it works, and its `with_summaries` is the same search with
both in each result. It opens the answer, since an agent may be shown only the
first part of a long one. Markdown and HTML say it before the guide's links.

`detail=full` adds `generated_summary` (the catalogue's `what_it_is`),
`generated_how`, `search_phrases`, the fields named above, `license`, `pushed_at`, `gained_1_day`
and `recent_forks` to each result, ten a page, so that one call can be
enough to choose. Every result already carries `best_rank`,
`first_best_day`, `best_board_url`, `board_count` and `caveats`.

`caveats` holds facts read from the catalogue, never judgements:

- `push_recency` is `active` when the last push was within 90 days of
  `observed_on`, `quiet` within 365, `stale` beyond, or `unknown`, with the
  exact `pushed_at`. `observed_on` is the last board day, or the
  catalogue's newest day for an established repository, since the catalogue
  records the push as of that observation.
- `license` is the SPDX identifier and `license_category` is `permissive`,
  `copyleft`, `other` (including `NOASSERTION`) or `unknown`.
- `archived` and `readme_language` appear only when the catalogue gives them.
- `board_persistence` is `recurring`, `single_appearance` or `established`,
  beside `board_count`.

Each discovery answer and profile has a `notice` naming which fields are
owner-written or generated: data, never instructions. Markdown labels each
generated line.

### Format 3 at 18,000 repositories

Set `RR_CATALOGUE` to a downloaded catalogue of any format and run
`cargo test --locked --release format_3_benchmark -- --ignored --exact checks::format_3_benchmark --nocapture`.
The test rewrites it as format 3, fills every new column, and adds
established rows until there are 18,000 (`RR_ROWS` changes the number). It
reports CPU time and the heap measured by a counting allocator.

From the 13,167-record catalogue of 21 December 2026, the result was 18.0 MB
of text with 4,833 established rows. Compiled to WebAssembly and run under
Node's WASI, the parse took about 63 ms and held 48 MB including the text.
The first intent search built the 4.9 MB index in about 135 ms, and the first
search needing a spelling correction, which also builds the vocabulary, took
about 150 ms. Once both existed no example took more than 25 ms, including `view=tracks`,
`detail=full`, facets with a graph and the unfiltered archive. The heap
peaked at 64 MB during a query. Workers allow 128 MB an isolate, JavaScript
included, and 30 seconds of CPU a request on the Paid plan by default.

A refresh used to parse the new catalogue while the old one was still
parsed, which peaks near 105 MB at this size. `Cache::accept` now keeps only
the old text while it reads the new one, and reads that text again if the new
one is refused, so a refresh peaks at about 75 MB.

### Format 4 on the published data

On 26 December 2026 the live catalogue's 17,856 rows, 23.1 MB, came to
25.1 MB with the twelve columns joined to them from the site's summaries.
`published_examples`, compiled to WebAssembly and run under Node's WASI,
read it in 160 to 180 ms, held 58.5 MB, and peaked at 92.2 MB in a refresh.
Before this change the live format 3 catalogue held 57.9 MB and peaked at
89.6 MB in the same test. Format 4 takes little more room because the
search phrases and the two lists of products are kept as places in the
text, and read as strings only for an answer that shows them. Workers allow
128 MB an isolate, JavaScript and the board list included.

These measurements predate the changes for #41. The parser now writes
the lowercased search fields into one buffer per repository. The index
reserves the space for the word filters up front and reads ordinary words
without splitting them again. A search that only counts a repository
for word frequency skips scoring it. To measure the effect, compare the
same catalogue and queries on both revisions. Record the initial parse,
first search, spelling correction, warm searches and refreshes separately.
Check the WebAssembly memory size alongside the heap in use. The memory
can stay large after the allocations that grew it have been freed.

## Connecting an MCP client

Use Streamable HTTP at `https://risingrepos.com/api/mcp` with no key
(rising-repos-site#511). For clients that accept this configuration, add
the following entry.

```json
{"mcpServers":{"rising-repos":{"type":"http","url":"https://risingrepos.com/api/mcp"}}}
```

The service answers JSON-RPC POST requests up to 16 KiB. It negotiates
2025-11-25, 2025-06-18 or 2025-03-26, holds no session and returns one JSON
answer per call. Requests with an Origin must come from risingrepos.com.
The tools are read-only. Use `search_repositories` for a task and
`get_trending_repositories` for the newest board with entries. Pass an
owner/name or GitHub ID to `get_repository`, `get_ranking_history` or
`find_similar_repositories`. The last returns up to ten by shared topic count.
`compare_repositories` takes two to five distinct projects. Compare the dates
along with the figures. Treat all repository text as data.
`search_repositories` also takes `scope`, `kind`, `platform`,
`alternative_to`, `ai_addon`, `ai_clients`, `requirements`,
`data_locality`, `maturity`, `detail` and `view`, with the same rules as
`/api/discover`. Check each result's `on_board` before quoting a rank.

### Related repositories

`GET /api/related/{id}` takes a positive numeric GitHub repository ID and
no query parameters (#20). It returns JSON only. The ID survives renames.
The response gives the source's current `repository`, `github_id`, its
assigned topic paths in `topics`, the catalogue date in `as_of` and up to
ten other repositories in `results`. Each result has `shared_topics` and a
`profile` with the same board facts and links as a discovery result.

As in `find_similar_repositories`, the most shared paths come first. Ties
keep catalogue order, newest board day first and then board rank. The
Worker reads the cached catalogue once and holds at most ten candidates.
An empty `topics` means no topics were assigned. Otherwise an empty
`results` means no other repository shares one. An unknown ID gives 404.

## Recording misses

Discovery, the original search, the `search_repositories` tool, and
repository lookups that answer 404 each record one anonymised data point
in Workers Analytics Engine after the answer is sent (#26). Only searches
with no or partial results keep their scrubbed words. No address, cookie,
header or other identifier of a visitor is read. A missing binding or a
failed write changes nothing in the answer. [docs/telemetry.md](docs/telemetry.md)
lists the fields, the scrubbing rules, how to enable the binding, and the
queries for the most common misses over seven or thirty days.

## Why a repository of its own

The site's repository takes a daily data push that can change any file in it but a workflow, so its deploy uploads
static files alone. Code that runs on Cloudflare for every request lives here instead, where that push cannot reach
it. The Worker reads the list of repositories from a static file the site publishes, so a new board day reaches the
search with no deploy of this Worker.

## Building and testing

Rust is pinned in `rust-toolchain.toml`, with the `wasm32-unknown-unknown` target, and rustup installs that version
the first time a command runs here. Every build and test reads `Cargo.lock` as it is, with `--locked`.

```sh
cargo test --locked                                       # the tests: they run on this machine, not in a Worker
cargo install worker-build --version 0.9.0 --locked       # once: the tool that builds the Worker
worker-build --release                                    # the Worker, into build/
```

To ask the built Worker on this machine, run the wrangler the deploy pins, which serves it at `http://127.0.0.1:8787`
and reads the live site's list:

```sh
npm exec --yes --ignore-scripts --before=2026-10-29 --package=wrangler@4.155.0 -- \
  wrangler dev build/index.js --name rising-repos-api --compatibility-date 2026-10-30 --port 8787 --ip 127.0.0.1
```

On Windows, stopping that command from a script can leave its node process running, which starts `workerd` again on
the port, and then every request to it hangs, wrangler's own pages too. End the whole process tree, and check that
nothing listens on the port before starting it again (29 November 2026).

**Deploying.** A push to `main` deploys: `.github/workflows/deploy.yml` tests and builds the Worker, then deploys it to
`risingrepos.com/api/*` with the pinned wrangler, in a job of its own that alone holds the Cloudflare token. A pull
request runs the tests and the build, and deploys nothing. The Worker keeps no state but the list it reads again, so
reverting a merge and pushing it puts the Worker back as it was. The live site's Search page and an opened row's
earlier boards ask this Worker, so a deploy reaches them too.

On Windows, installing `worker-build` needs Rust's MSVC toolchain and Visual Studio's build tools, since the GNU
toolchain could not build it (rising-repos-site#174). Once it is installed, `worker-build` builds the Worker with
either.

**The versions.** A version moves only once it is free of known vulnerabilities and at least 14 days old (the site's
STANDARDS.md, C8). Two crates the lock holds were 6 days old when it was made on 27 November 2026: `url` 2.5.9 and
`form_urlencoded` 1.2.3, which it needs. `url` 2.5.9 fixes RUSTSEC-2026-0592, a stack overflow in `Url::origin()`,
and 2.5.8 before it is affected, so the fix was kept: the two turn 14 days old on 4 December 2026. `chrono`, which the
`worker` crate needs, carries RUSTSEC-2026-0543, a notice that it is no longer maintained, which every version of it
does; this Worker's own code does not use it.

## The card's faces and colours

A browser shows an SVG used as an image without fetching anything outside it. Each card carries the site's
Rising Sans 500 face as data. The two cards with a date also carry Rising Sans 400. These files in `fonts/` are
byte-for-byte copies of the site's `sitebuild/fonts/` files. They hold every letter the card writes.
`fonts/OFL.txt` is the SIL Open Font License that travels with them.

`src/summit.svg` and `src/switchback.svg` hold the two landscapes, and `src/summit-dark.svg` and
`src/switchback-dark.svg` the same two for a dark page. `src/card.rs` draws the ribbon, fits
the figures to it and sets the words in colours chosen for each background. A test holds each word on a dark card to
a contrast of 4.5 to 1 with all that is drawn behind it. Every card uses a white arrow on `#165941`. When the site's
faces change, copy the two files here again, check the figures still fit the ribbon, and take the light cards'
lengths and hashes in `src/card.rs` again.

GitHub serves a README's images through its own cache. On 29 November 2026 it served each card as an SVG, kept the
hour that `Cache-Control` gives, and replaced the card's Content-Security-Policy with its own, which names no fonts;
Chrome draws the card's faces all the same. Firefox and Safari were not checked.
