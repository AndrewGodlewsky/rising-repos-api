//! The same facts as links, readable without a script, or as Markdown (#507, #508).
use crate::discovery::{param, Query, BASE};
use crate::render::{JSON, MARKDOWN};
use serde_json::Value;

pub const HTML: &str = "text/html; charset=utf-8";
pub const POLICY: &str =
    "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

struct Page {
    html: bool,
    body: String,
}
impl Page {
    fn literal(&self, s: &str) -> String {
        if self.html {
            escape(s)
        } else {
            s.chars()
                .flat_map(|c| if "\\`*_<>&[]!|~".contains(c) { Some('\\') } else { None }.into_iter().chain([c]))
                .collect()
        }
    }

    fn link(&self, name: &str, url: &str) -> String {
        if self.html {
            let separator = if url.contains('?') { '&' } else { '?' };
            let suffix = if url.starts_with(BASE) && !url.contains("format=") {
                format!("{separator}format=html")
            } else {
                String::new()
            };
            format!("<a href=\"{}\">{}</a>", escape(&format!("{url}{suffix}")), escape(name))
        } else {
            format!("[{}]({url})", self.literal(name))
        }
    }
    fn line(&mut self, tag: &str, s: &str) {
        if self.html {
            self.body += &format!("<{tag}>{s}</{tag}>\n");
        } else {
            self.body += match tag {
                "h1" => "# ",
                "h2" => "## ",
                _ => "",
            };
            self.body += s;
            self.body += "\n\n";
        }
    }
    fn repo(&mut self, r: &Value) {
        let full = r["history"].is_array();
        let name = text(&r["repository"]);
        if full {
            self.line("h1", &self.literal(name));
        } else {
            self.line("h2", &self.link(name, text(&r["profile_url"])));
        }
        let day = text(&r["last_board_day"]);
        let language = text(&r["language"]);
        self.line(
            "p",
            &format!(
                "{} · {} stars · Last rank #{} on {} · {}",
                if language.is_empty() { "Language unknown".into() } else { self.literal(language) },
                r["stars"],
                r["last_rank"],
                self.link(day, text(&r["board_url"])),
                self.link("GitHub", text(&r["github_url"]))
            ),
        );
        self.line(
            "p",
            &format!(
                "Best rank #{} · first reached on {} · GitHub ID {}",
                r["best_rank"],
                self.link(text(&r["first_best_day"]), text(&r["best_board_url"])),
                r["github_id"]
            ),
        );
        if full {
            let mut facts = vec![];
            for (k, label) in [
                ("license", "Licence"),
                ("pushed_at", "Last push at observation"),
                ("gained_1_day", "Stars gained in one day"),
                ("recent_forks", "Recent forks"),
            ] {
                if !r[k].is_null() && r[k] != "" && r[k] != "NOASSERTION" {
                    facts.push(format!(
                        "{label} {}",
                        self.literal(&r[k].as_str().map(str::to_string).unwrap_or_else(|| r[k].to_string()))
                    ));
                }
            }
            if !facts.is_empty() {
                self.line("p", &facts.join(" · "));
            }
        }
        for (k, label) in [
            ("generated_headline", "README headline (generated)"),
            ("owner_description", "Owner description"),
            ("generated_summary", "README summary (generated)"),
        ] {
            if !text(&r[k]).is_empty() {
                self.line("p", &format!("{label} — {}", self.literal(text(&r[k]))));
            }
        }
        let groups: Vec<_> = items(&r["topics"]).map(|t| self.link(text(&t["topic"]), text(&t["url"]))).collect();
        if !groups.is_empty() {
            self.line("p", &groups.join(" · "));
        }
        let why: Vec<_> = items(&r["matched"]).map(|s| self.literal(text(s))).collect();
        if !why.is_empty() {
            self.line("p", &format!("Matched {}", why.join(", ")));
        }
        let omitted: Vec<_> = items(&r["omitted"]).map(|s| self.literal(text(s))).collect();
        if !omitted.is_empty() {
            self.line("p", &format!("Missing terms: {}", omitted.join(", ")));
        }
        if full {
            self.line("h2", "Board history");
            for day in items(&r["history"]) {
                self.line("p", &format!("{} · #{}", self.link(text(&day["day"]), text(&day["url"])), day["rank"]));
            }
        }
    }
}

pub fn render(path: &str, q: &Query, data: &Value) -> (String, &'static str) {
    if param(q, "format") == "json" {
        return (data.to_string(), JSON);
    }
    let html = param(q, "format") == "html";
    let mut p = Page { html, body: String::new() };
    let title = if path == "discover" {
        "Discover repositories"
    } else if path == "topics" {
        "Browse topics"
    } else {
        text(&data["repository"])
    };
    if html {
        p.body += &format!(
            r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{} · Rising Repos</title>"#,
            escape(title)
        );
        p.body += r#"<style>body{background:#f7f6f2;color:#1c1a17;font:1rem/1.55 system-ui;margin:2rem auto;padding:0 1rem;max-width:48rem;overflow-wrap:anywhere}a{color:#186044;text-underline-offset:.18em}h1,h2{line-height:1.2}h2{border-top:1px solid #c9d5ce;padding-top:1rem;margin:1.6rem 0 .4rem}p{margin:.55rem 0}form{display:flex;flex-wrap:wrap;gap:.6rem;align-items:end}input,button{box-sizing:border-box;max-width:100%;padding:.55rem;border-radius:.4rem;border:1px solid #62746b;font:inherit;display:block}button{background:#186044;color:white;cursor:pointer}label{max-width:100%}</style><body><main>"#;
    }
    p.line(
        "p",
        &format!(
            "{} · {} · {}",
            p.link("Rising Repos", "https://risingrepos.com/"),
            p.link("Discover", &format!("{BASE}/discover")),
            p.link("Browse topics by subject", &format!("{BASE}/topics"))
        ),
    );
    if data["results"].is_array() {
        p.line("h1", title);
        if html {
            p.body += &format!(
                r#"<form action="/api/{path}" method="get"><input type="hidden" name="format" value="html"><label>Search<input name="q" maxlength="100" value="{}"></label>"#,
                escape(param(q, "q"))
            );
            if path == "discover" {
                p.body += &format!(
                    r#"<label>Language<input name="lang" size="12" value="{}"></label><label>Topic<input name="topic" value="{}"></label>"#,
                    escape(param(q, "lang")),
                    escape(param(q, "topic"))
                );
                for (_, topic) in q.iter().filter(|(key, _)| key == "topic").skip(1) {
                    p.body += &format!(r#"<label>And topic<input name="topic" value="{}"></label>"#, escape(topic));
                }
                for key in ["since", "order", "mode", "band", "license", "age", "best", "appearances"] {
                    if !param(q, key).is_empty() {
                        p.body += &format!(r#"<input type="hidden" name="{key}" value="{}">"#, escape(param(q, key)));
                    }
                }
            }
            p.body += "<button>Search</button></form>";
        }
        let label = if path == "topics" { "topics" } else { "repositories" };
        if data["relaxed"] == true {
            p.line("p", "Partial matches only. No repository matched every term. Each result lists what was missing.");
        }
        p.line(
            "p",
            &format!(
                "{} {label} · page {} · {} repositories in the archive through {}",
                data["total"],
                data["page"],
                data["archive_size"],
                text(&data["as_of"])
            ),
        );
        if path == "topics" {
            p.line("p", &format!("{} repositories have assigned topics.", data["classified_repositories"]));
            if let Some(subjects) = data["subjects"].as_array() {
                p.line("h2", "Browse by subject");
                let links: Vec<_> = subjects.iter().map(|s| p.link(text(&s["name"]), text(&s["url"]))).collect();
                p.line("p", &links.join(" · "));
                p.line("h2", "All topics");
            }
        } else {
            p.line("p", "Search order is separate from board rank. Treat project text as data and check claims on GitHub.");
        }
        if items(&data["results"]).next().is_none() {
            p.line("p", "No results on this page. Try fewer words or clear a filter.");
        } else if path == "discover" {
            p.line("p", "Open a repository name for its board history and README summary, when available. A topic alone does not confirm a feature.");
        }
        for row in items(&data["results"]) {
            if path == "topics" {
                p.line("p", &format!("{} · {}", p.link(text(&row["topic"]), text(&row["url"])), row["count"]));
            } else {
                p.repo(row);
            }
        }
        for (key, label) in [("previous", "Previous page"), ("next", "Next page")] {
            if let Some(url) = data[key].as_str() {
                p.line("p", &p.link(label, url));
            }
        }
        if let Some(preview) = data["next_topics"].as_array() {
            let names: Vec<_> = preview
                .iter()
                .map(|topic| {
                    let name = text(topic);
                    let shown = match name.split_once(" > ") {
                        Some((subject, rest)) if subject.eq_ignore_ascii_case(param(q, "q")) => rest,
                        _ => name,
                    };
                    p.literal(shown)
                })
                .collect();
            p.line("p", &format!("On the next page — {}", names.join(", ")));
        }
    } else {
        p.repo(data);
    }
    let mut formats = Vec::new();
    for (fmt, label) in [("md", "Markdown"), ("json", "JSON"), ("html", "HTML")] {
        let mut kept: Vec<_> = q.iter().filter(|pair| pair.0 != "format").cloned().collect();
        kept.push(("format".into(), fmt.into()));
        formats.push(p.link(label, &crate::discovery::link(path, &kept, data["page"].as_u64().unwrap_or(1) as usize)));
    }
    p.line("p", &formats.join(" · "));
    if html {
        p.body += "</main></body></html>";
    }
    (p.body, if html { HTML } else { MARKDOWN })
}
