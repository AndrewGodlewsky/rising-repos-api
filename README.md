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

- `/api/badge/<owner>/<name>`: the card, an SVG of the best rank the repository has reached on any board and the board
  day it first reached it, or 404 for a repository on no board;
- `/api/go/<owner>/<name>`: the link under the card, a 302 to `/days/<board day>/?open=<owner>/<name>`, that board
  day's page with the repository's row opened, or to the site's root for a repository on no board. While the
  service holds no list, since the site could not be read, it leads to the root as well, and no browser keeps that.

The site's opened row writes the snippet that names both (rising-repos-site, `sitebuild/templates/js/opened-row.js`),
and an owner pastes it once and never has to change it, the design's first goal
(rising-repos-site, `docs/superpowers/specs/2026-11-29-readme-badge-design.md`). So neither address is renamed or taken
away, since a change to either breaks every README that holds it; where `/api/go/` leads can change, to a page for
each repository when there is one.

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

The README card, `/api/badge/<owner>/<name>` (rising-repos-site#333), is drawn in the site's own faces, and carries
them inside it as data, since a browser shows an SVG used as an image without fetching anything outside it. The three
files in `fonts/`, Rising Sans 400 and 500 and Rising Mono 500, are byte-for-byte copies of the site's
`sitebuild/fonts/` files, which are cut to the characters the site's own text uses, printable ASCII among them, so they
hold every letter the card writes; `fonts/OFL.txt` is the SIL Open Font License that travels with them.

Its colours, written in `src/card.rs`, are the site's light theme's (`sitebuild/templates/css/tokens.css` there):
`--bg` `#f7f6f2`, `--line-strong`, `--text` `#1b1a16`, `--text-2` `#55524a`, `--text-3` `#6b675d`, and `--accent`
`#12704b`, and its icon is the site's own. When the site's faces, those tokens, or its icon change, copy them here
again; the site's design note says the same from its side.

GitHub serves a README's images through its own cache. On 29 November 2026 it served each card as an SVG, kept the
hour that `Cache-Control` gives, and replaced the card's Content-Security-Policy with its own, which names no fonts;
Chrome draws the card's faces all the same. Firefox and Safari were not checked.
