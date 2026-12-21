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

It also answers a README's card, which an owner pastes into their repository's README
([rising-repos-site#333](https://github.com/AndrewGodlewsky/rising-repos-site/issues/333)):

- `/api/badge/<owner>/<name>` returns the card as an SVG, or 404 for a repository on no board.
- `/api/go/<owner>/<name>`: the link under the card, a 302 to `/days/<board day>/?open=<owner>/<name>`, that board
  day's page with the repository's row opened, or to the site's root for a repository on no board. While the
  service holds no list, since the site could not be read, it leads to the root as well, and no browser keeps that.

The card takes two optional choices (#4, rising-repos-site#333). For example,
`/api/badge/magnitudedev/magnitude?style=switchback&rank=hide` draws Switchback without the number.

- `style=summit` and `style=switchback` draw a mountain and give the board day the repository first reached its best
  rank. Both are 272 by 96 pixels. `style=plain` leaves out the mountain and the date and is 190 by 64 pixels.
- `rank=show` gives the best rank on any board, however high the number. `rank=hide` leaves the number out of the
  drawing, title and accessible name. The link still leads to the same board day.

An absent or unrecognised choice takes its default, Summit for the style and a visible rank for the number. This
also applies to cards already in READMEs. If a key appears twice, its first value counts.

The site's builder at `/readme-card/?repo=<owner>/<name>` writes a snippet that names both addresses. An owner
pastes it once and never has to change it (rising-repos-site#333). Neither address is renamed or taken away, since
that would break every README that holds it. Where `/api/go/` leads can change, to a page for each repository when
there is one.

## Discovering repositories

The [service index](https://risingrepos.com/api/) links to examples and the
[OpenAPI description](https://risingrepos.com/api/openapi.json). The original
search and README cards still read the small list. A separate cache reads
`/catalogue.tsv` from the same site on demand. Both refresh after ten minutes.
The catalogue adds GitHub IDs, board facts, generated README text and topic
paths (rising-repos-site#505 to #510). A numeric profile link survives a rename.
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
topic, generated headline, generated summary and owner description, with
repeated words saturating and long fields normalised by length. A word must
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
without topics still appear in ordinary results.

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

Catalogue format 2 appends `created_at` and `star_band` after `what_it_is`.
Either field may be empty. The Worker still reads format 1 and omits the
age and band groups until the catalogue refreshes. The small list used for
cards and the original search keeps its existing format.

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

`src/summit.svg` and `src/switchback.svg` hold the two landscapes. `src/card.rs` draws the ribbon, fits the
figures to it and sets the words in colours chosen for each background. All three styles use a white arrow on
`#165941`. When the site's faces change, copy the two files here again and check the figures still fit the ribbon.

GitHub serves a README's images through its own cache. On 29 November 2026 it served each card as an SVG, kept the
hour that `Cache-Control` gives, and replaced the card's Content-Security-Policy with its own, which names no fonts;
Chrome draws the card's faces all the same. Firefox and Safari were not checked.
