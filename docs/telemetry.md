# Retrieval telemetry

The service records which searches a visiting agent could not satisfy, so that new synonyms, topics and benchmark
cases follow evidence (#26). It writes to a [Workers Analytics Engine](https://developers.cloudflare.com/analytics/analytics-engine/)
dataset after each answer is sent.

## What is recorded

One data point per answer from these endpoints:

| Endpoint (`blob2`, `index1`) | Recorded when |
| --- | --- |
| `discover` | Every `/api/discover` answer |
| `mcp:search_repositories` | Every successful `search_repositories` tool call |
| `search` | Every `/api/search` answer |
| `profile` | `/api/profile/<owner>/<name>` or `/api/profile/<id>` answers 404 |
| `repo` | `/api/repo/<owner>/<name>` answers 404 |

| Column | Holds |
| --- | --- |
| `blob1` | Outcome: `hit`, `zero` (no results), `relaxed` (partial results) or `not_found` |
| `blob2` | Endpoint, as above. `index1` repeats it. |
| `blob3` | `q`, scrubbed. Empty for a `hit`. |
| `blob4` | `lang`, scrubbed. Empty for a `hit`. |
| `blob5` | Each `topic`, scrubbed, joined by ` \| `. Empty for a `hit`. |
| `blob6` | `intent` or `literal`. Empty for a `hit` and for lookups. |
| `blob7` | The distinct omitted terms on the page, scrubbed. Only for `relaxed`. |
| `blob8` | The `owner/name` or ID asked for, scrubbed. Only for `not_found`. |
| `double1` | The answer's total result count |

A `hit` carries no query text at all. It only feeds the daily counts. Discovery's `scope`, `kind`, `platform`,
`alternative_to`, `detail` and `view` (#25), and its `ai_addon`, `ai_clients`, `requirements`, `data_locality` and
`maturity` (rising-repos-site#659), are not recorded: a miss under one of them keeps only its words,
language and topics.

## What is never recorded

`src/telemetry.rs` builds each event from a fixed set of named query parameters, the lookup key and the result count.
It never receives the request, so it cannot read an IP address, cookie, authorisation header, user agent or other
identifier of the visitor, and no unrecognised parameter is copied. Every text field is scrubbed first:

- a word containing `@` becomes `[email]`;
- a link (`://`, `www.`, or `host.tld/path`) becomes `[url]`;
- an IPv4 or IPv6 address becomes `[ip]`;
- a credential becomes `[token]`. This covers known key prefixes such as `ghp_`, `github_pat_`, `sk-`, `xoxb-`,
  `AKIA` and `eyJ`, any `token=`, `password:` or similar assignment, long hexadecimal strings and UUIDs, and runs of
  16 or more mixed letters and digits;
- a run of seven or more digits becomes `[number]`.

The rest is lowercased, stripped of control characters and cut to 100 characters. Unit tests in `src/telemetry.rs`
check each rule, and check that a forwarded address or cookie passed as a parameter never appears in an event.

## Failure never reaches an answer

The write runs inside `ctx.waitUntil()` after the response is built. Without the binding, `emit` returns at once.
The dataset's write call reports a failure as an error, which is ignored. Analytics Engine also documents that
`writeDataPoint()` "will return immediately" and writes in the background.

## The binding

The code looks for a binding named `RETRIEVAL`. Without it, nothing is recorded and the service behaves exactly as
before. The deploy's flags cannot declare a binding, so the deploy job in `.github/workflows/deploy.yml` writes this
file just before deploying, and passes it with `--config`:

```toml
[[analytics_engine_datasets]]
binding = "RETRIEVAL"
dataset = "rising_repos_api_retrieval"
```

A `--dry-run` of the pinned wrangler 4.155.0 with that file uploads the same bundle as without it and lists
`env.RETRIEVAL (rising_repos_api_retrieval)` as the Worker's one binding. The dataset needs no setup in the
dashboard: Analytics Engine "datasets are created automatically the first time you write to them after defining the
binding" ([get started](https://developers.cloudflare.com/analytics/analytics-engine/get-started/)). To stop
recording, remove that step and the `--config` flag.

Limits ([limits](https://developers.cloudflare.com/analytics/analytics-engine/limits/)): one data point per answer is
far inside 250 per invocation, 20 blobs, 16 KB of blobs and a 96-byte index. Data is kept for three months. Workers
Paid includes 10 million data points written and 1 million read queries a month
([pricing](https://developers.cloudflare.com/analytics/analytics-engine/pricing/)).

## Querying

Send SQL in the body of a `POST` to the
[SQL API](https://developers.cloudflare.com/analytics/analytics-engine/sql-api/), with an API token holding
**Account | Account Analytics | Read**. Count with `SUM(_sample_interval)`, never `COUNT()`, because Analytics Engine
samples. Change `'7' DAY` to `'30' DAY` for the longer window.

```sh
curl "https://api.cloudflare.com/client/v4/accounts/$CLOUDFLARE_ACCOUNT_ID/analytics_engine/sql" \
  --header "Authorization: Bearer $CLOUDFLARE_ANALYTICS_TOKEN" \
  --data "SELECT blob3 AS q, SUM(_sample_interval) AS misses FROM rising_repos_api_retrieval
          WHERE blob1 = 'zero' AND timestamp > NOW() - INTERVAL '7' DAY
          GROUP BY q ORDER BY misses DESC LIMIT 50"
```

Top relaxed queries, with what they lacked:

```sql
SELECT blob3 AS q, blob7 AS omitted, SUM(_sample_interval) AS times
FROM rising_repos_api_retrieval
WHERE blob1 = 'relaxed' AND timestamp > NOW() - INTERVAL '7' DAY
GROUP BY q, omitted ORDER BY times DESC LIMIT 50
```

Top repository lookups that found nothing:

```sql
SELECT blob2 AS endpoint, blob8 AS asked, SUM(_sample_interval) AS times
FROM rising_repos_api_retrieval
WHERE blob1 = 'not_found' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY endpoint, asked ORDER BY times DESC LIMIT 50
```

Daily totals for each endpoint, against zero and relaxed answers:

```sql
SELECT toStartOfDay(timestamp) AS day, blob2 AS endpoint, blob1 AS outcome, SUM(_sample_interval) AS answers
FROM rising_repos_api_retrieval
WHERE timestamp > NOW() - INTERVAL '30' DAY
GROUP BY day, endpoint, outcome ORDER BY day, endpoint, outcome
```
