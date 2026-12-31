//! The query service of risingrepos.com. The modules hold the logic and its tests; this file only joins them to
//! Cloudflare's runtime: it reads the request, fetches the site's list when the isolate needs it, and sends the answer.

mod cache;
mod card;
#[cfg(test)]
mod checks;
mod contract;
mod discovery;
mod filters;
mod list;
mod mcp;
mod render;
mod retrieval;
mod route;
mod search;
mod shards;
mod telemetry;
mod views;

use std::cell::RefCell;
use std::time::Duration;

use worker::{console_error, event, Context, Date, Delay, Env, Fetch, Request, Response, Result};

use crate::cache::{Cache, Plan};
use crate::card::SVG;
use crate::render::MARKDOWN;
use crate::route::Route;
use crate::shards::{Fetched, CATALOGUE_URL};

/// The site's list of every repository ever on a board (rising-repos-site#177). The catalogue's addresses are in
/// `shards`, which reads it in parts when the site publishes a manifest (#34).
const LIST_URL: &str = "https://risingrepos.com/repos.tsv";

/// The search's own address, which a page's next address is made from.
const SEARCH_URL: &str = "https://risingrepos.com/api/search";

/// What a README's card may do when it is opened at its own address: nothing but use its own style and faces.
const CARD_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; font-src data:";

/// How long a cache, GitHub's among them, may keep a card or its link: a best rank changes at most once a board
/// day, so an hour keeps a new one from waiting long (rising-repos-site#333).
const CARD_CACHE: &str = "public, max-age=3600";

/// What a browser may keep of the link's answer when the service holds no list: nothing, so that the next click
/// finds the board day once the list is back (rising-repos-site#333).
const NOT_KEPT: &str = "no-store";

/// How long a request that waits for another's fetch sleeps between looks at the cache.
const WAIT_STEP: Duration = Duration::from_millis(25);

thread_local! {
    /// The list this isolate holds between requests. The isolate has one thread, but it can run several requests at
    /// once, taking turns at each await, so no borrow of the cache is held across an await, and `Cache::plan` marks
    /// a fetch as begun before its request waits on the site.
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    static CATALOGUE: RefCell<Cache> = RefCell::new(Cache::default());
}

type Store = &'static std::thread::LocalKey<RefCell<Cache>>;

#[event(fetch)]
async fn fetch(request: Request, env: Env, context: Context) -> Result<Response> {
    let indexed = route::indexed(&request.path());
    let response = serve(request, env, context).await?;
    if !indexed {
        response.headers().set("X-Robots-Tag", route::NOINDEX)?;
    }
    Ok(response)
}

/// The answer to `request`, which `fetch` sends with the header that keeps it out of search indexes (#36).
async fn serve(request: Request, env: Env, context: Context) -> Result<Response> {
    let url = request.url()?;
    let path = url.path().strip_prefix("/api/").unwrap_or("unknown");
    if path.is_empty() || url.path() == "/api" {
        return answer(include_str!("index.md").into(), MARKDOWN, 200, &[]);
    }
    if path == "openapi.json" {
        return answer(contract::document().to_string(), render::JSON, 200, &[]);
    }
    let profile = path
        .strip_prefix("profile/")
        .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b)));
    let related = path.strip_prefix("related/");
    let rpc = if path == "mcp" {
        match mcp::receive(request).await? {
            Ok(call) => Some(call),
            Err(response) => return Ok(response),
        }
    } else {
        None
    };
    let discovery = matches!(path, "discover" | "topics") || profile.is_some() || related.is_some() || rpc.is_some();
    let (store, source) = if discovery { (&CATALOGUE, CATALOGUE_URL) } else { (&CACHE, LIST_URL) };
    if discovery && url.query().unwrap_or("").len() > 2048 {
        return answer(format!("Query too long. {}\n", render::GUIDE), MARKDOWN, 414, &[]);
    }
    let query: Vec<(String, String)> =
        url.query_pairs().map(|(key, value)| (key.into_owned(), value.into_owned())).collect();
    let route = route::route(url.path(), &query);
    if !discovery && route == Route::NotFound {
        return answer(render::not_found(), MARKDOWN, 404, &[]);
    }
    if discovery && !contract::valid(path, &query) {
        return answer(render::error("Invalid filters. See https://risingrepos.com/api/ for the filters."), render::JSON, 400, &[]);
    }
    loop {
        let now = now_ms();
        match store.with(|cache| cache.borrow_mut().plan(now)) {
            Plan::Use => break,
            // The answer goes out from the list held, and the fetch and the reading of the new list run after it.
            Plan::RefreshBehind => {
                context.wait_until(refresh(now, store, source));
                break;
            }
            Plan::Fetch => {
                refresh(now, store, source).await;
                break;
            }
            // Another request is fetching the first list. Sleeping costs no CPU; once its fetch ends, the plan says
            // to use the list, or, if it failed, to fetch again.
            Plan::Wait => Delay::from(WAIT_STEP).await,
        }
    }
    // What the answer says about a miss, recorded after it is sent and never from the request itself (#26).
    let mut event = None;
    let response = store.with(|cache| {
        let cache = cache.borrow();
        if let Some(call) = rpc {
            let reply = mcp::call(&call, cache.list());
            event = telemetry::tool(&call, &reply);
            return mcp::respond(reply, 200);
        }
        let Some(list) = cache.list() else {
            // A reader who follows a card's link is led home all the same; only what an agent asks for says that the
            // list is not loaded (rising-repos-site#333).
            return match &route {
                Route::Go { owner, name } => redirect(render::go(None, owner, name)),
                _ => answer(render::not_loaded(), MARKDOWN, 503, &[]),
            };
        };
        if discovery {
            if let Some(key) = related {
                return match discovery::related(list, key) {
                    Some(data) => answer(data.to_string(), render::JSON, 200, &[]),
                    None => answer(render::error("Repository not found in the archive."), render::JSON, 404, &[]),
                };
            }
            let data = match profile {
                Some(key) => match discovery::profile(list, key) {
                    Some(data) => data,
                    None => {
                        event = Some(telemetry::missing("profile", key));
                        return answer(render::error("Repository not found in the archive."), render::JSON, 404, &[]);
                    }
                },
                None if path == "topics" => discovery::topics(list, &query),
                None => {
                    let data = discovery::discover(list, &query);
                    event = Some(telemetry::discovery("discover", &query, &data));
                    data
                }
            };
            let (body, kind) = views::render(path, &query, &data);
            return answer(body, kind, 200, &[("Content-Security-Policy", views::POLICY)]);
        }
        match &route {
            Route::Search(asked) => {
                let found = search::search(list, asked);
                event = Some(telemetry::search(&query, found.len()));
                let (body, kind) = render::search_answer(&found, asked, SEARCH_URL);
                answer(body, kind, 200, &[])
            }
            Route::Repo { owner, name, json } => match search::find(list, owner, name) {
                Some(repo) => {
                    let (body, kind) = render::repo_answer(&repo, *json);
                    answer(body, kind, 200, &[])
                }
                None => {
                    event = Some(telemetry::missing("repo", &format!("{owner}/{name}")));
                    answer(render::repo_not_found(owner, name), MARKDOWN, 404, &[])
                }
            },
            Route::Badge { owner, name, style, theme, show_rank } => {
                let drawn = search::find(list, owner, name)
                    .and_then(|repo| repo.history.best())
                    .and_then(|(day, rank)| card::card(*style, *theme, show_rank.then_some(rank), day));
                match drawn {
                    Some(svg) => {
                        answer(svg, SVG, 200, &[("Content-Security-Policy", CARD_POLICY), ("Cache-Control", CARD_CACHE)])
                    }
                    None => answer(render::repo_not_found(owner, name), MARKDOWN, 404, &[]),
                }
            }
            Route::Go { owner, name } => redirect(render::go(Some(list), owner, name)),
            Route::NotFound => answer(render::not_found(), MARKDOWN, 404, &[]),
        }
    });
    if let Some(event) = event {
        telemetry::emit(&env, &context, event);
    }
    response
}

fn now_ms() -> f64 {
    Date::now().as_millis() as f64
}

/// Ask the site for the list, and keep it if it can be read. A failure keeps the list held, and is logged. The
/// catalogue is asked for through its manifest first, and read in the parts it names (#34).
async fn refresh(began: f64, store: Store, source: &'static str) {
    let fetched = if source == CATALOGUE_URL {
        // Copied, since no borrow of the cache is held across an await.
        let held = store.with(|cache| cache.borrow().names().to_vec());
        shards::fetch(get, &held).await
    } else {
        get(source.to_string()).await.and_then(|text| text.map(Fetched::Whole).ok_or_else(|| "it answered 404".into()))
    };
    store.with(|cache| {
        let mut cache = cache.borrow_mut();
        match fetched {
            Ok(Fetched::Unchanged) => cache.unchanged(began),
            Ok(Fetched::Parts(names, parts)) => {
                if let Err(error) = cache.accept_named(names, parts, began) {
                    console_error!("the catalogue's parts were not used: {error}");
                }
            }
            Ok(Fetched::Whole(text)) => {
                if (source == CATALOGUE_URL) != text.starts_with("# rising-repos catalogue,") {
                    cache.failed(began);
                    console_error!("unexpected list from {source}");
                } else if let Err(error) = cache.accept(text, began) {
                    console_error!("the list from {source} was not used: {error}");
                }
            }
            Err(error) => {
                cache.failed(began);
                console_error!("the list could not be fetched from {source}: {error}");
            }
        }
        // A value the pipeline added before this service knew it (rising-repos-site#659).
        if let Some(list) = cache.list().filter(|list| !list.unread.is_empty()) {
            console_error!("the catalogue has values this service does not know: {}", list.unread.join(", "));
        }
    });
}

/// The text at `source`, or nothing when the site answers 404, which says that a catalogue's manifest is not published
/// (#34). Its bytes are taken as they came and checked as UTF-8, which costs less CPU than having the runtime turn the
/// text into a string first.
async fn get(source: String) -> std::result::Result<Option<String>, String> {
    let mut response =
        Fetch::Url(source.parse().map_err(|error| format!("{error}"))?).send().await.map_err(|error| error.to_string())?;
    match response.status_code() {
        200 => {}
        404 => return Ok(None),
        other => return Err(format!("it answered {other}")),
    }
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map(Some).map_err(|error| error.to_string())
}

/// The answer of a card's link: a redirect to `to`, which a browser keeps as long as a card when `kept`, and not at
/// all when it was made without a list.
fn redirect((to, kept): (String, bool)) -> Result<Response> {
    let kept_for = if kept { CARD_CACHE } else { NOT_KEPT };
    answer(String::new(), MARKDOWN, 302, &[("Location", &to), ("Cache-Control", kept_for)])
}

/// The answer: `body` as `kind` with `status`, and each of `extra`'s headers beside the two every answer carries.
fn answer(body: String, kind: &str, status: u16, extra: &[(&str, &str)]) -> Result<Response> {
    let response = Response::ok(body)?.with_status(status);
    let headers = response.headers();
    headers.set("Content-Type", kind)?;
    headers.set("X-Content-Type-Options", "nosniff")?;
    for (name, value) in extra {
        headers.set(name, value)?;
    }
    Ok(response)
}
