use crate::{contract, discovery::*, list::List, views};
use serde_json::json;

const HEADER: &str = "# rising-repos catalogue, format 1\nfull_name\tlanguage\tstars\tlast_board_day\tlast_rank\thistory\tdescription\tgithub_id\theadline\ttopics\tlicense\tpushed_at\tgained_1_day\trecent_forks\twhat_it_is\n";

fn catalogue() -> List {
    let mut lines = String::from(HEADER);
    lines.push_str("a/kit\tRust\t44\t2026-05-01\t1\t2026-05-01:1\tWindows performance <b>hi</b>\t12\t\t[]\t\t\t\t\t\n");
    lines.push_str("b/windows\tPython\t222\t2026-04-01\t2\t2026-02-01:2,2026-04-01:2\t[x](https://fake.example)\t14\tWindows debloat\t[\"Windows > Cleanup\"]\tMIT\t\t4\t1\tRemoves optional software.\n");
    lines.push_str(
        "c/macos\tRust\t11\t2026-03-01\t1\t2026-03-01:1\tperformance\t15\tmacOS tuning\t[\"Desktop > Mac\"]\t\t\t\t\t\n",
    );
    List::parse(lines).unwrap()
}
fn q(s: &str) -> Vec<(String, String)> {
    vec![("q".into(), s.into())]
}

#[test]
fn generated_fields_and_missing_summaries_are_searchable() {
    let list = catalogue();
    for (s, source) in [
        ("debloat", "generated headline"),
        ("cleanup", "topic"),
        ("optional", "generated summary"),
        ("hi", "owner description"),
    ] {
        let data = discover(&list, &q(s));
        assert_eq!(data["total"], 1);
        assert!(data["results"][0]["matched"][0].as_str().unwrap().contains(source));
    }
}
#[test]
fn relevance_prefers_a_direct_match_without_changing_the_board_order() {
    let list = catalogue();
    let mut query = q("windows");
    assert_eq!(discover(&list, &query)["results"][0]["repository"], "b/windows");
    query.push(("order".into(), "newest".into()));
    assert_eq!(discover(&list, &query)["results"][0]["repository"], "a/kit");
    query.push(("lang".into(), "PYTHON".into()));
    assert_eq!(discover(&list, &query)["total"], 1);
    query.push(("since".into(), "1".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
}
#[test]
fn archive_orders_apply_before_paging_and_count_every_board_day() {
    let mut input = String::from(HEADER);
    for rank in 1..=21 {
        input.push_str(&format!(
            "a/r{rank}\tRust\t{rank}\t2026-05-01\t{rank}\t2026-05-01:{rank}\tKit\t{rank}\t\t[]\t\t\t\t\t\n"
        ));
    }
    input.push_str("b/kit\tRust\t20\t2026-04-30\t4\t2026-04-29:2,2026-04-30:4\tTool\t22\t\t[]\t\t\t\t\t\n");
    let list = List::parse(input).unwrap();
    for (order, first) in [("newest", "a/r1"), ("stars", "a/r21"), ("boards", "b/kit"), ("name", "b/kit"), ("best", "a/r1")] {
        let mut query = q("kit");
        query.push(("order".into(), order.into()));
        assert!(contract::valid("discover", &query), "{order}");
        let answer = discover(&list, &query);
        assert_eq!(answer["results"][0]["repository"], first, "{order}");
        assert_eq!(answer["results"][0]["board_count"], if first == "b/kit" { 2 } else { 1 });
        if order == "best" {
            assert_eq!(answer["results"][2]["repository"], "b/kit");
        }
        if order == "name" {
            assert_eq!(answer["name_matches"], 1);
            query.push(("page".into(), "2".into()));
            assert_eq!(discover(&list, &query)["results"][0]["repository"], "a/r20");
        }
    }
}

#[test]
fn every_topic_must_match_before_ordering_and_paging() {
    let mut input = String::from(HEADER);
    for rank in 1..=23 {
        let topics = match rank {
            1 => r#"["Docs > Tables"]"#,
            2 => r#"["Data > CSV & TSV"]"#,
            _ => r#"["Data > CSV & TSV","Docs > Tables"]"#,
        };
        input.push_str(&format!(
            "a/r{rank}\tRust\t{rank}\t2026-05-01\t{rank}\t2026-05-01:{rank}\tKit\t{rank}\t\t{topics}\t\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = vec![
        ("topic".into(), "docs > tables".into()),
        ("topic".into(), "Data > CSV & TSV".into()),
        ("order".into(), "stars".into()),
    ];
    assert!(contract::valid("discover", &query));
    let first = discover(&list, &query);
    assert_eq!(first["total"], 21);
    assert_eq!(first["results"][0]["repository"], "a/r23");
    let url = "https://risingrepos.com/api/discover?topic=docs%20%3E%20tables&topic=Data%20%3E%20CSV%20%26%20TSV&order=stars";
    assert_eq!(first["next"], format!("{url}&page=2"));
    query.push(("page".into(), "2".into()));
    let second = discover(&list, &query);
    assert_eq!(second["previous"], url);
    assert_eq!(second["results"].as_array().unwrap().len(), 1);
    assert_eq!(second["results"][0]["repository"], "a/r3");
    assert!(views::render("discover", &query, &second).0.contains(&format!("{url}&format=json&page=2")));
    query.push(("format".into(), "html".into()));
    let html = views::render("discover", &query, &second).0;
    assert!(html.contains(r#"name="topic" value="docs &gt; tables""#));
    assert!(html.contains(r#"name="topic" value="Data &gt; CSV &amp; TSV""#));
}

#[test]
fn a_subject_and_its_path_can_share_an_assignment_but_partial_text_cannot_waive_a_topic() {
    let list = catalogue();
    let mut query = q("windows optional clutter");
    query.push(("topic".into(), "Windows".into()));
    query.push(("topic".into(), "Windows > Cleanup".into()));
    let answer = discover(&list, &query);
    assert_eq!(answer["relaxed"], true);
    assert_eq!(answer["total"], 1);
    query.push(("topic".into(), "Desktop".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
    query.pop();
    query.push(("lang".into(), "Rust".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
    query.pop();
    query.push(("since".into(), "1".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
    assert_eq!(discover(&list, &[("topic".into(), String::new())])["total"], 3);
}

#[test]
fn only_discovery_topics_can_repeat_and_the_trail_is_bounded() {
    let topic = |s: &str| ("topic".to_owned(), s.to_owned());
    let mut selection = vec![topic("A"), topic("B"), topic("C"), topic("A > X"), topic("B > Y"), topic("C > Z")];
    assert!(contract::valid("discover", &selection));
    assert!(!contract::valid("topics", &selection));
    selection.push(topic("D"));
    assert!(!contract::valid("discover", &selection));
    assert!(!contract::valid("discover", &[topic("Windows"), topic("windows")]));
    assert!(!contract::valid("discover", &[topic("A"), topic(" ")]));
    assert!(!contract::valid("discover", &[topic("A"), topic("B\nC")]));
    assert!(!contract::valid("discover", &[topic("A"), topic(&"é".repeat(251))]));
    assert!(!contract::valid("discover", &[("q".into(), "a".into()), ("q".into(), "b".into())]));
    let api = contract::document();
    let params = api["paths"]["/discover"]["get"]["parameters"].as_array().unwrap();
    let topics = params.iter().find(|p| p["name"] == "topic").unwrap();
    assert_eq!(topics["schema"]["type"], "array");
    assert_eq!(topics["schema"]["maxItems"], 6);
    assert_eq!(topics["explode"], true);
}

#[test]
fn connections_count_all_matches_once_before_paging_and_ignore_the_result_order() {
    let mut input = String::from(HEADER);
    for rank in 1..=22 {
        let topics = match rank {
            21 => r#"["Docs > Tables","Docs > Layout","Data > CSV"]"#,
            22 => "[]",
            _ => r#"["Docs > Tables"]"#,
        };
        input.push_str(&format!(
            "a/r{rank}\tRust\t{rank}\t2026-05-01\t{rank}\t2026-05-01:{rank}\tKit\t{rank}\t\t{topics}\t\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = vec![("format".into(), "json".into())];
    let plain = discover(&list, &query);
    assert!(plain.get("graph").is_none());
    query.push(("graph".into(), "subjects".into()));
    let first = discover(&list, &query);
    assert_eq!(first["total"], 22);
    assert_eq!(first["results"], plain["results"]);
    let graph = &first["graph"];
    assert_eq!(graph["nodes"], json!([{"topic":"Docs","count":21},{"topic":"Data","count":1}]));
    assert_eq!(graph["edges"], json!([[0, 1, 1]]));
    for order in contract::ORDERS {
        let mut next = query.clone();
        next.push(("page".into(), "2".into()));
        next.push(("order".into(), (*order).into()));
        assert_eq!(discover(&list, &next)["graph"], *graph);
    }
    query[1].1 = "topics".into();
    query.push(("topic".into(), "DOCS > TABLES".into()));
    let narrowed = discover(&list, &query);
    assert_eq!(narrowed["graph"]["nodes"], json!([{"topic":"Data > CSV","count":1},{"topic":"Docs > Layout","count":1}]));
    assert_eq!(narrowed["graph"]["edges"], json!([[0, 1, 1]]));
    query.push(("topic".into(), "Data > CSV".into()));
    assert_eq!(discover(&list, &query)["total"], 1);
}

#[test]
fn graph_pages_are_disjoint_and_independent_of_result_pages() {
    let mut input = String::from(HEADER);
    for rank in 1..=12 {
        input.push_str(&format!(
            "a/r{rank}\tRust\t42\t2026-05-01\t{rank}\t2026-05-01:{rank}\tKit\t{rank}\t\t[\"Tools > App {rank:02}\"]\t\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = vec![("format".into(), "json".into()), ("graph".into(), "topics".into())];
    let first = discover(&list, &query);
    assert_eq!(first["graph"]["total"], 12);
    assert_eq!(first["graph"]["nodes"].as_array().unwrap().len(), 10);
    assert_eq!(first["graph"]["nodes"][9]["topic"], "Tools > App 10");
    assert_eq!(first["graph"]["edges"], json!([]));
    query.push(("graph_page".into(), "2".into()));
    assert!(contract::valid("discover", &query));
    let next = discover(&list, &query);
    assert_eq!(next["results"], first["results"]);
    assert_eq!(next["graph"]["nodes"], json!([{"topic":"Tools > App 11","count":1},{"topic":"Tools > App 12","count":1}]));
    query[2].1 = "1000000".into();
    assert_eq!(discover(&list, &query)["graph"]["nodes"], json!([]));
}

#[test]
fn graph_counts_follow_the_final_text_matches_and_hard_filters() {
    let list = catalogue();
    let mut query = q("windows optional clutter");
    query.extend([("format".into(), "json".into()), ("graph".into(), "topics".into())]);
    let found = discover(&list, &query);
    assert_eq!(found["relaxed"], true);
    assert_eq!(found["graph"]["nodes"], json!([{"topic":"Windows > Cleanup","count":1}]));
    for (key, value) in [("lang", "Rust"), ("since", "1"), ("topic", "Desktop"), ("mode", "literal")] {
        query.push((key.into(), value.into()));
        let data = discover(&list, &query);
        assert_eq!(data["total"], 0);
        assert_eq!(data["graph"]["nodes"], json!([]));
        assert_eq!(data["graph"]["edges"], json!([]));
        query.pop();
    }
}

#[test]
fn only_json_discovery_accepts_a_graph_and_its_own_page() {
    let mut query = vec![("graph".to_owned(), "topics".to_owned())];
    assert!(!contract::valid("discover", &query));
    query.push(("format".into(), "json".into()));
    assert!(contract::valid("discover", &query));
    assert!(!contract::valid("topics", &query));
    query[0].1 = "unknown".into();
    assert!(!contract::valid("discover", &query));
    query[0].1 = "subjects".into();
    assert!(contract::valid("discover", &query));
    query.push(("graph_page".into(), "0".into()));
    assert!(!contract::valid("discover", &query));
    query.remove(0);
    query[1].1 = "1".into();
    assert!(!contract::valid("discover", &query));
}

#[test]
fn a_subject_beyond_the_first_twenty_topics_can_be_followed_without_a_form() {
    let mut input = String::from(HEADER);
    for i in 1..=22 {
        let subject = if i <= 20 { "Apps" } else { "Images & Photos" };
        input.push_str(&format!("a/r{i}\tRust\t42\t2026-05-01\t{i}\t2026-05-01:{i}\tTest\t{i}\t\t[\"{subject} > Item {i}\"]\t\t\t\t\t\n"));
    }
    let list = List::parse(input).unwrap();
    let first = topics(&list, &[]);
    assert_eq!(first["results"].as_array().unwrap().len(), 20);
    assert_eq!(first["total"], 22);
    let md = views::render("topics", &[], &first).0;
    let address = "https://risingrepos.com/api/topics?q=Images%20%26%20Photos";
    assert_eq!(md.matches(&format!(r"[Images \& Photos]({address})")).count(), 1, "{md}");
    assert!(md.find("[Apps]").unwrap() < md.find(r"[Images \& Photos]").unwrap());
    let html = views::render("topics", &[("format".into(), "html".into())], &first).0;
    assert!(html.contains(&format!("href=\"{address}&amp;format=html\">Images &amp; Photos</a>")));
    let query = q("Images & Photos");
    let narrowed = topics(&list, &query);
    assert_eq!(narrowed["total"], 2);
    assert_eq!(narrowed["results"][0]["topic"], "Images & Photos > Item 21");
    assert!(!views::render("topics", &query, &narrowed).0.contains("[Apps]"));
    let second = topics(&list, &[("page".into(), "2".into())]);
    assert_eq!(second["results"], narrowed["results"]);
    assert!(!views::render("topics", &[], &second).0.contains("[Apps]"));
}
#[test]
fn a_filtered_page_names_only_the_topics_on_the_next_page() {
    let mut input = String::from(HEADER);
    for i in 1..=43 {
        input.push_str(&format!(
            "a/r{i}\tRust\t42\t2026-05-01\t{i}\t2026-05-01:{i}\tTest\t{i}\t\t[\"Images > Tool {i:02} & more\"]\t\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    assert!(topics(&list, &[])["next_topics"].is_null());
    let mut query = q("images");
    let first = topics(&list, &query);
    query.push(("page".into(), "2".into()));
    let second = topics(&list, &query);
    let names: Vec<_> = second["results"].as_array().unwrap().iter().map(|item| &item["topic"]).collect();
    assert_eq!(first["next_topics"], json!(names));
    let md = views::render("topics", &query, &second).0;
    assert!(md.contains(r"Tool 41 \& more, Tool 42 \& more, Tool 43 \& more"));
    query.push(("format".into(), "html".into()));
    let html = views::render("topics", &query, &second).0;
    assert!(html.contains("Tool 41 &amp; more, Tool 42 &amp; more, Tool 43 &amp; more"));
    query[1].1 = "3".into();
    assert!(topics(&list, &query)["next_topics"].is_null());
}
#[test]
fn topic_and_id_links_reach_the_same_history_with_earliest_best_rank() {
    let list = catalogue();
    let groups = topics(&list, &q("Cleanup"));
    assert_eq!(groups["classified_repositories"], 2);
    assert_eq!(groups["results"][0]["url"], "https://risingrepos.com/api/discover?topic=Windows%20%3E%20Cleanup");
    let r = discover(&list, &[("topic".into(), "Windows > Cleanup".into())]);
    assert_eq!(r["total"], 1);
    assert_eq!(r["results"][0]["profile_url"], "https://risingrepos.com/api/profile/14");
    let results = views::render("discover", &[], &r).0;
    assert!(results.contains("Open a repository name"));
    assert!(results.contains("[b/windows](https://risingrepos.com/api/profile/14)"));
    let html = views::render("discover", &[("format".into(), "html".into())], &r).0;
    assert!(html.contains("A topic alone does not confirm a feature."));
    let empty = discover(&list, &q("absent"));
    assert!(!views::render("discover", &[], &empty).0.contains("Open a repository name"));
    assert_eq!(r["results"][0]["best_rank"], 2);
    assert_eq!(r["results"][0]["first_best_day"], "2026-02-01");
    assert_eq!(r["results"][0]["best_board_url"], "https://risingrepos.com/days/2026-02-01/");
    assert_eq!(r["results"][0]["board_url"], "https://risingrepos.com/days/2026-04-01/");
    let p = profile(&list, "14").unwrap();
    assert_eq!(p, profile(&list, "B/Windows").unwrap());
    assert_eq!(p["first_best_day"], "2026-02-01");
    assert_eq!(p["history"][1]["rank"], 2);
    assert!(profile(&list, "b/unknown").is_none());
    let md = views::render("profile/14", &[], &p).0;
    assert!(md.contains("Removes optional software."));
    assert!(md.contains("first reached on [2026-02-01](https://risingrepos.com/days/2026-02-01/)"));
    assert!(!md.contains("[x]("));
    let html = views::render("profile/12", &[("format".into(), "html".into())], &profile(&list, "12").unwrap()).0;
    assert!(html.contains("&lt;b&gt;hi&lt;/b&gt;"));
}
#[test]
fn rank_evidence_leads_to_the_page_containing_the_row() {
    let list = catalogue();
    let mut repo = lookup(&list, "14").unwrap();
    repo.last_rank = 51;
    assert_eq!(record(repo, false)["board_url"], "https://risingrepos.com/days/2026-04-01/more/");
    repo.last_rank = 50;
    assert_eq!(record(repo, false)["board_url"], "https://risingrepos.com/days/2026-04-01/");
}
#[test]
fn meaning_keeps_platforms_and_has_a_literal_option() {
    let list = catalogue();
    let mut query = q("improving Windows performance");
    let result = discover(&list, &query);
    assert_eq!(result["total"], 2);
    assert_eq!(result["results"][0]["matched"][1], "performance via cleanup in topic");
    query.push(("mode".into(), "literal".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
    assert_eq!(discover(&list, &q("Linux monitoring"))["total"], 0);
}
#[test]
fn only_an_empty_intent_search_can_offer_partial_matches() {
    let list = catalogue();
    let mut query = q("windows optional clutter");
    let answer = discover(&list, &query);
    assert_eq!(answer["relaxed"], true);
    assert_eq!(answer["total"], 1);
    assert_eq!(answer["results"][0]["omitted"], json!(["clutter"]));
    assert!(views::render("discover", &query, &answer).0.contains("Missing terms: clutter"));
    query.push(("format".into(), "html".into()));
    assert!(views::render("discover", &query, &answer).0.contains("Partial matches"));
    query.push(("mode".into(), "literal".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
    let complete = discover(&list, &q("windows optional software"));
    assert_eq!(complete["relaxed"], false);
    assert_eq!(complete["total"], 1);
}

#[test]
fn partial_results_keep_filters_platforms_and_a_minimum_of_two_distinct_terms() {
    let list = catalogue();
    for word in ["linux optional software", "clutter optional", "clutter optional optional", "linux abc xyz"] {
        assert_eq!(discover(&list, &q(word))["total"], 0);
    }
    for (key, value) in [("lang", "Rust"), ("topic", "Desktop"), ("since", "1")] {
        let mut query = q("windows optional clutter");
        query.push((key.into(), value.into()));
        assert_eq!(discover(&list, &query)["total"], 0);
    }
}

#[test]
fn counts_replace_only_their_own_filter_across_all_pages_and_keep_the_same_graph() {
    let mut input = HEADER.replace("format 1", "format 2").replace("what_it_is\n", "what_it_is\tcreated_at\tstar_band\n");
    for n in 1..=24 {
        let (lang, license, creation, band) = match n {
            1 => ("Rust", "MIT", "2024-01-01T23:59:59Z", "1k–5k"),
            2 => ("Rust", "MIT", "2024-01-02T00:00:00Z", "1k–5k"),
            3 => ("Rust", "Apache-2.0", "2024-04-01T00:00:00Z", "1k–5k"),
            4 => ("Go", "MIT", "2024-04-01T00:00:00Z", "1k–5k"),
            5 => ("Rust", "", "", ""),
            _ => ("Rust", "MIT", "2024-04-01T00:00:00Z", "5k+"),
        };
        let topic = if n == 24 { "Tools > Extra" } else { "Tools > Build" };
        input.push_str(&format!(
            "a/r{n}\t{lang}\t5000\t2024-04-01\t{n}\t2024-01-01:1,2024-04-01:{n}\tbuild\t{n}\t\t[\"{topic}\"]\t{license}\t\t\t\t\t{creation}\t{band}\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = vec![("format".into(), "json".into()), ("facets".into(), "1".into()), ("graph".into(), "topics".into())];
    let answer = discover(&list, &query);
    assert_eq!(answer["results"].as_array().unwrap().len(), 20);
    assert_eq!(answer["facets"]["license"]["MIT"], 22);
    assert_eq!(answer["facets"]["age"]["90d"], 22);
    assert_eq!(answer["facets"]["age"]["1y"], 1);
    assert_eq!(answer["facets"]["age"]["unknown"], 1);
    assert_eq!(answer["facets"]["band"]["unknown"], 1);
    assert_eq!(answer["facets"]["license"]["unknown"], 1);
    for (key, value) in [("since", "1"), ("best", "10"), ("appearances", "2"), ("lang", "Rust"), ("license", "MIT"), ("age", "90d")] {
        query.push((key.into(), value.into()));
    }
    assert!(contract::valid("discover", &query));
    let answer = discover(&list, &query);
    assert_eq!(answer["total"], 20);
    assert_eq!(answer["facets"]["band"]["5k+"], 19);
    assert_eq!(answer["facets"]["lang"]["Go"], 1);
    assert_eq!(answer["facets"]["license"]["Apache-2.0"], 1);
    assert_eq!(answer["facets"]["age"][""], 21);
    assert_eq!(answer["graph"]["nodes"][0]["count"], 19);
    query.push(("band".into(), "1k–5k".into()));
    let only = discover(&list, &query);
    assert_eq!(only["total"], 1);
    assert_eq!(only["results"][0]["github_id"], 2);
    assert_eq!(only["graph"]["nodes"][0]["count"], 1);
    assert_eq!(only["facets"]["band"]["5k+"], 19);
    query.last_mut().unwrap().1 = "unknown".into();
    let none = discover(&list, &query);
    assert_eq!(none["total"], 0);
    assert_eq!(none["graph"]["nodes"], json!([]));
    assert_eq!(none["facets"]["band"][""], 20);
}

#[test]
fn the_old_catalogue_does_not_invent_ages_or_bands_and_each_choice_has_its_own_text_matches() {
    let list = catalogue();
    let mut query = q("windows optional clutter");
    assert!(discover(&list, &query).get("facets").is_none());
    query.extend([("format".into(), "json".into()), ("facets".into(), "1".into()), ("lang".into(), "Rust".into())]);
    let answer = discover(&list, &query);
    assert_eq!(answer["total"], 0);
    assert_eq!(answer["facets"]["lang"]["Python"], 1);
    assert!(answer["facets"].get("age").is_none());
    assert!(answer["facets"].get("band").is_none());
    assert_eq!(discover(&list, &[("appearances".into(), "2".into())])["total"], 1);
    assert_eq!(discover(&list, &[("age".into(), "90d".into())])["total"], 0);
    for (key, value) in [("best", "0"), ("age", "7"), ("appearances", "-1"), ("facets", "1"), ("license", "a/b")] {
        assert!(!contract::valid("discover", &[(key.into(), value.into())]));
    }
    assert!(!contract::valid("topics", &[("best".into(), "10".into())]));
}

#[test]
fn a_full_match_in_one_language_keeps_the_partial_choice_in_another() {
    let mut input = String::from(HEADER);
    for (rank, lang, words) in [(1, "Rust", "map coffee shops"), (2, "Go", "map coffee")] {
        input.push_str(&format!(
            "x/r{rank}\t{lang}\t500\t2025-01-01\t{rank}\t2025-01-01:{rank}\t{words}\t{rank}\t\t[]\tMIT\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = q("map coffee shops");
    query.extend([("format".into(), "json".into()), ("facets".into(), "1".into())]);
    let data = discover(&list, &query);
    assert_eq!(data["total"], 1);
    assert_eq!(data["facets"]["lang"], json!({"":1,"Go":1,"Rust":1}));
    query.push(("lang".into(), "Go".into()));
    assert_eq!(discover(&list, &query)["relaxed"], true);
}

#[test]
fn the_board_window_changes_membership_but_keeps_the_whole_history() {
    let mut input = String::from(HEADER);
    for n in 1..=10 {
        let first = if n == 10 { "2025-01-01:8," } else { "" };
        input.push_str(&format!(
            "x/r{n}\tRust\t500\t2025-01-{n:02}\t101\t{first}2025-01-{n:02}:101\tx\t{n}\t\t[]\tMIT\t\t\t\t\n"
        ));
    }
    let list = List::parse(input).unwrap();
    let mut query = vec![("format".into(), "json".into()), ("facets".into(), "1".into()), ("since".into(), "7".into())];
    let data = discover(&list, &query);
    assert_eq!(data["total"], 7);
    assert_eq!(data["facets"]["since"], json!({"":10,"7":7,"30":10,"90":10}));
    assert_eq!(data["facets"]["best"], json!({"":7,"10":1,"50":1,"100":1}));
    assert_eq!(data["facets"]["appearances"], json!({"":7,"2":1}));
    query.push(("best".into(), "10".into()));
    assert_eq!(discover(&list, &query)["results"][0]["repository"], "x/r10");
    query.push(("appearances".into(), "5".into()));
    assert_eq!(discover(&list, &query)["total"], 0);
}

#[test]
fn age_is_in_utc_calendar_days_and_never_guessed() {
    use crate::filters::age_days;
    assert_eq!(age_days("2024-01-01T23:59:59Z", "2025-01-01"), Some(366));
    assert_eq!(age_days("2024-02-29T03:00:00+00:00", "2025-02-28"), Some(365));
    for invalid in ["", "2023-02-29T00:00:00Z", "2026-01-01T10:00:00Z", "2024-01-01"] {
        assert_eq!(age_days(invalid, "2025-01-01"), None);
    }
}

#[test]
fn schema_and_parameters_agree_on_discovery_modes() {
    let schema = contract::document();
    assert_eq!(
        schema["paths"]["/discover"]["get"]["responses"]["200"]["content"]["application/json"]["schema"]["properties"]
            ["relaxed"]["type"],
        "boolean"
    );
    let params = schema["paths"]["/discover"]["get"]["parameters"].as_array().unwrap();
    assert!(params.iter().any(|p| p["name"] == "mode" && p["schema"]["enum"] == json!(["intent", "literal"])));
    assert!(!contract::valid("discover", &[("mode".into(), "other".into())]));
    assert!(!contract::valid("topics", &[("page".into(), "0".into())]));
}
#[test]
fn related_follows_the_id_and_keeps_the_first_ten_by_shared_topic_count() {
    let mut text = String::from(HEADER);
    for rank in 1..=14 {
        let topics = match rank {
            1 | 14 => r#"["Document OCR > Tables","File Conversion > CSV"]"#,
            13 => r#"["Document OCR > Layout"]"#,
            _ => r#"["Document OCR > Tables"]"#,
        };
        text.push_str(&format!(
            "new/name{rank}\tRust\t2\t2026-05-01\t{rank}\t2026-05-01:{rank}\tTool\t{rank}\t\t{topics}\t\t\t\t\t\n"
        ));
    }
    let renamed = List::parse(text.replace("new/name1\t", "later/moved\t")).unwrap();
    let list = List::parse(text).unwrap();
    let answer = related(&list, "1").unwrap();
    assert_eq!(answer["repository"], "new/name1");
    assert_eq!(answer["github_id"], 1);
    let rows = answer["results"].as_array().unwrap();
    let ids: Vec<_> = rows.iter().map(|row| row["profile"]["github_id"].as_u64().unwrap()).collect();
    assert_eq!(ids, vec![14, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(rows[0]["shared_topics"], json!(["Document OCR > Tables", "File Conversion > CSV"]));
    assert_eq!(rows[1]["shared_topics"], json!(["Document OCR > Tables"]));
    assert!(rows.iter().all(|row| row["profile"].get("history").is_none()));
    let msg = json!({"id":7,"params":{"name":"find_similar_repositories","arguments":{"repository":"new/name1"}}});
    assert_eq!(crate::mcp::call(&msg, Some(&list))["result"]["structuredContent"]["results"], answer["results"]);
    assert_eq!(related(&renamed, "1").unwrap()["repository"], "later/moved");
    assert_eq!(related(&renamed, "1").unwrap()["results"], answer["results"]);
}

#[test]
fn related_distinguishes_no_topics_from_no_neighbours_and_unknown_ids() {
    let list = catalogue();
    for (key, topics) in [("12", json!([])), ("14", json!(["Windows > Cleanup"]))] {
        let answer = related(&list, key).unwrap();
        assert_eq!(answer["topics"], topics);
        assert_eq!(answer["results"], json!([]));
    }
    for key in ["", "0", "+14", "b/windows", "14/extra", "999", "18446744073709551616"] {
        assert!(related(&list, key).is_none());
    }
    assert!(contract::valid("related/14", &[]));
    assert!(!contract::valid("related/14", &q("Windows")));
    assert!(!contract::valid("related/14", &[("format".into(), "html".into())]));
    let content = &contract::document()["paths"]["/related/{id}"]["get"]["responses"]["200"]["content"];
    assert_eq!(content["application/json"]["schema"]["properties"]["results"]["maxItems"], 10);
    assert_eq!(content.as_object().unwrap().len(), 1);
}

#[test]
fn tool_calls_use_the_same_data_and_reject_unbounded_or_unsupported_arguments() {
    let list = catalogue();
    let call = |name: &str, args| crate::mcp::call(&json!({"id":7,"params":{"name":name,"arguments":args}}), Some(&list));
    let found = call("search_repositories", json!({"q":"Windows debloat"}));
    assert_eq!(found["result"]["structuredContent"], discover(&list, &q("Windows debloat")));
    let today = call("get_trending_repositories", json!({}));
    assert_eq!(today["result"]["structuredContent"]["total"], 1);
    let project = json!({"repository":"b/windows"});
    let history = call("get_ranking_history", project.clone());
    assert_eq!(history["result"]["structuredContent"]["history"][1]["rank"], 2);
    let related = call("find_similar_repositories", project);
    assert_eq!(related["result"]["structuredContent"]["results"], json!([]));
    let compared = call("compare_repositories", json!({"repositories":["a/kit","14"]}));
    assert_eq!(compared["result"]["structuredContent"]["repositories"][1]["best_rank"], 2);
    for args in [json!(["a/kit"]), json!(["14", "b/windows"]), json!(["1", "2", "3", "4", "5", "6"])] {
        assert_eq!(call("compare_repositories", json!({"repositories":args}))["error"]["code"], -32602);
    }
    assert_eq!(call("get_repository", json!({"repository":"x/y"}))["result"]["isError"], true);
    assert_eq!(call("get_repository", json!({"repository":"14","write":true}))["error"]["code"], -32602);
}

/// A small catalogue reproducing the five failures measured on the live service in #24: a typo with no match, an
/// acronym the catalogue rarely writes, a competitor that never names the product it replaces, a long query with no
/// full match, and a compound written without its hyphen.
fn benchmark() -> List {
    let rows = [
        ("pg/postgrest", "REST API for any Postgres database", "Serve a REST API from Postgres", "Databases > Postgres Tools", "PostgREST turns a PostgreSQL database into an API."),
        ("pg/pgcli", "Postgres CLI with autocompletion", "Interactive Postgres client", "Databases > Postgres Tools", "A terminal client for PostgreSQL."),
        ("pg/pgweb", "Web-based database browser for Postgres", "Browse Postgres in a browser", "Databases > Postgres Tools", "Explore a PostgreSQL database."),
        ("pg/pgbackrest", "Reliable Postgres backup and restore", "Backups for Postgres", "Databases > Backups", "Back up PostgreSQL clusters."),
        ("pg/pgvector", "Open-source vector similarity search for Postgres", "Vector search in Postgres", "Databases > Vector Search", "Store embeddings in PostgreSQL."),
        ("pg/neon", "Serverless Postgres", "Serverless Postgres with branching", "Databases > Hosted Databases", "Neon separates storage and compute."),
        ("k8/kube-prometheus", "Cluster monitoring for Kubernetes", "Kubernetes monitoring with Prometheus", "Observability > Kubernetes Monitoring", "Collects Kubernetes metrics."),
        ("k8/kubetail", "Real-time logging dashboard for Kubernetes", "Kubernetes log viewer", "Observability > Logs", "Tail logs and monitor Kubernetes workloads."),
        ("k8/kueue", "Kubernetes-native job queueing", "Job queues for Kubernetes", "Kubernetes > Scheduling", "Queues batch jobs on Kubernetes."),
        ("k8/kind", "Kubernetes in Docker", "Local Kubernetes clusters in Docker", "Kubernetes > Local Clusters", "Runs Kubernetes nodes as containers."),
        ("k8/lens", "The K8s IDE", "Desktop IDE for K8s clusters", "Kubernetes > Dashboards", "Manage Kubernetes clusters from a desktop app."),
        ("api/bruno", "Opensource IDE For Exploring and Testing API's (lightweight alternative to Postman/Insomnia)", "Open-source IDE for exploring and testing APIs offline", "API Tools > API Clients", "Bruno is an open-source API client. It is an alternative to Postman."),
        ("api/yaak", "The most intuitive desktop API client", "Desktop API client for REST, GraphQL and gRPC", "API Tools > API Clients", "Yaak is a desktop API client for testing APIs."),
        ("api/httpie", "Command-line HTTP client", "Human-friendly HTTP client for the terminal", "CLI Tools > HTTP Clients", "Make HTTP requests from a shell."),
        ("notes/affine", "There can be more than Notion and Miro.", "Open-source local-first workspace merging docs, whiteboard and databases", "Notes & PKM > Note Taking Apps", "AFFiNE is a privacy-focused, local-first workspace and alternative to Notion and Miro."),
        ("notes/joplin", "Note taking and to-do application", "Open-source notes with sync", "Notes & PKM > Note Taking Apps", "Keeps notes in Markdown."),
        ("pi/pihole", "Network-wide ad blocking", "DNS sinkhole that runs on a Raspberry Pi", "Networking > DNS", "A lightweight ad blocker for a Raspberry Pi."),
        ("pi/dashboard", "Lightweight dashboard for Raspberry Pi", "Lightweight Raspberry Pi status page", "Home Lab > Dashboards", "Shows the temperature of a Raspberry Pi."),
        ("media/immich", "High performance self-hosted photo and video management solution.", "Self-hosted photo and video management for mobile and web", "Media Servers > Photo Libraries", "Immich is a self-hosted photo and video management solution."),
        ("food/norish", "Norish - A realtime, self-hosted recipe app for families & friends", "Self-hosted recipe manager importing from sites, video and photos", "Home & Lifestyle > Recipes & Pantry", "Norish is a self-hosted recipe manager. It imports recipes from photos and pasted text."),
        ("media/photoprism", "AI-Powered Photos App for the Decentralized Web", "Self-hosted AI photo library", "Media Servers > Photo Libraries", "PhotoPrism is a self-hosted photo library."),
        ("x/selfhosted-list", "A list of selfhosted software", "Directory of selfhosted services", "Self-Hosting > Directories", "Lists self-hosted applications."),
        ("yt-dlp/yt-dlp", "A feature-rich command-line audio/video downloader", "Download video from many sites", "Media > Downloaders", "yt-dlp downloads video and audio."),
        ("x/ytdlp-gui", "Desktop app for downloading video", "GUI for yt-dlp", "Media > Downloaders", "A window around yt-dlp."),
    ];
    let mut text = String::from(HEADER);
    for (n, (name, description, headline, topic, summary)) in rows.iter().enumerate() {
        let n = n + 1;
        text.push_str(&format!(
            "{name}\tRust\t{}\t2026-05-01\t{n}\t2026-05-01:{n}\t{description}\t{n}\t{headline}\t[\"{topic}\"]\tMIT\t\t\t\t{summary}\n",
            1000 - n
        ));
    }
    List::parse(text).unwrap()
}

fn names(answer: &serde_json::Value) -> Vec<&str> {
    answer["results"].as_array().unwrap().iter().map(|r| r["repository"].as_str().unwrap()).collect()
}

fn matched(answer: &serde_json::Value, repository: &str) -> Vec<String> {
    let row = answer["results"].as_array().unwrap().iter().find(|r| r["repository"] == repository).unwrap();
    row["matched"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect()
}

#[test]
fn a_one_letter_typo_recovers_the_word_it_meant() {
    let list = benchmark();
    let answer = discover(&list, &q("postgress"));
    assert_eq!(answer["total"], 6, "{answer}");
    assert_eq!(answer["relaxed"], false);
    assert!(matched(&answer, "pg/pgcli")[0].starts_with("postgress corrected to postgres in "), "{answer}");
    for (typo, meant) in [("kubernets", "k8/kind"), ("kubernets", "k8/kueue")] {
        assert!(names(&discover(&list, &q(typo))).contains(&meant), "{typo}");
    }
    // A known word is never corrected, and literal searches stay literal.
    let known = discover(&list, &q("postgres"));
    assert!(names(&known).iter().all(|r| !matched(&known, r).iter().any(|m| m.contains("corrected"))));
    let mut literal = q("postgress");
    literal.push(("mode".into(), "literal".into()));
    assert_eq!(discover(&list, &literal)["total"], 0);
}

#[test]
fn a_developer_acronym_finds_the_spelled_out_name() {
    let list = benchmark();
    let answer = discover(&list, &q("k8s monitoring"));
    let found = names(&answer);
    assert!(found.contains(&"k8/kube-prometheus") && found.contains(&"k8/kubetail"), "{answer}");
    assert!(matched(&answer, "k8/kube-prometheus").contains(&"k8s via kubernetes in topic".to_string()), "{answer}");
    assert!(!found.contains(&"k8/kind"), "a match still needs evidence of monitoring");
    let mut literal = q("k8s monitoring");
    literal.push(("mode".into(), "literal".into()));
    assert_eq!(discover(&list, &literal)["total"], 0);
}

#[test]
fn a_sparse_match_brings_its_topic_neighbours_below_it() {
    let list = benchmark();
    let answer = discover(&list, &q("postman alternative"));
    assert_eq!(names(&answer), ["api/bruno", "api/yaak"], "{answer}");
    assert_eq!(answer["relaxed"], false);
    assert_eq!(matched(&answer, "api/yaak")[0], "related via topic API Tools > API Clients");
    assert_eq!(answer["results"][1]["omitted"], json!(["postman", "alternative"]));
    assert!(answer["results"][0].get("omitted").is_none());
    // Neighbours only join a relevance order with no topic chosen, and never change the counts of a facet.
    for (key, value) in [("topic", "API Tools"), ("order", "stars"), ("mode", "literal")] {
        let mut query = q("postman alternative");
        query.push((key.into(), value.into()));
        assert!(!names(&discover(&list, &query)).contains(&"api/yaak"), "{key}={value}");
    }
    let mut counted = q("postman alternative");
    counted.extend([("format".into(), "json".into()), ("facets".into(), "1".into())]);
    assert_eq!(discover(&list, &counted)["total"], 1);
    // The graph counts direct matches only, so following its topic keeps exactly its count.
    let mut graphed = q("postman alternative");
    graphed.extend([("format".into(), "json".into()), ("graph".into(), "topics".into())]);
    let graph = discover(&list, &graphed);
    assert_eq!(graph["total"], 2);
    assert_eq!(graph["graph"]["nodes"], json!([{"topic":"API Tools > API Clients","count":1}]));
    graphed.push(("topic".into(), "API Tools > API Clients".into()));
    assert_eq!(discover(&list, &graphed)["total"], 1);
}

#[test]
fn a_long_query_relaxes_to_its_rarer_words_instead_of_returning_nothing() {
    let list = benchmark();
    let answer = discover(&list, &q("lightweight notion alternative raspberry pi"));
    assert_eq!(answer["relaxed"], true, "{answer}");
    assert_eq!(names(&answer), ["notes/affine"], "the product an alternative replaces is never dropped");
    assert_eq!(answer["results"][0]["omitted"], json!(["lightweight", "raspberry", "pi"]));
    assert_eq!(matched(&answer, "notes/affine"), ["notion in generated summary", "alternative in generated summary"]);
    // `pi` is a word, not the end of `api`.
    assert_eq!(names(&discover(&list, &q("pi"))), ["pi/dashboard", "pi/pihole"]);
}

#[test]
fn a_compound_without_its_hyphen_ranks_the_photo_libraries_first() {
    let list = benchmark();
    let answer = discover(&list, &q("selfhosted photo"));
    let found = names(&answer);
    let at = |name: &str| found.iter().position(|r| *r == name).unwrap_or_else(|| panic!("{name} in {answer}"));
    assert!(at("media/immich") < at("food/norish") && at("media/photoprism") < at("food/norish"), "{answer}");
    assert!(matched(&answer, "media/immich")[0].starts_with("selfhosted via self-host"), "{answer}");
    for query in ["ytdlp", "yt-dlp"] {
        let found = discover(&list, &q(query));
        assert_eq!(names(&found)[..2], ["yt-dlp/yt-dlp", "x/ytdlp-gui"], "{query}: {found}");
    }
}

#[test]
#[ignore = "supply a published catalogue to measure searches"]
fn published_examples() {
    let data = std::fs::read_to_string(std::env::var("RR_CATALOGUE").unwrap()).unwrap();
    let began = std::time::Instant::now();
    let list = List::parse(data).unwrap();
    println!("parse: {:?}", began.elapsed());
    let began = std::time::Instant::now();
    list.index();
    println!("index: {:?}, {} KB", began.elapsed(), list.index().bytes() / 1024);
    for s in [
        "improving Windows performance",
        "Windows performance debloat background activity settings",
        "self-hosted family photo library",
        "self-hosted photo library",
        "zzzznonexistentxyz",
        "postgress",
        "k8s monitoring",
        "postman alternative",
        "lightweight notion alternative raspberry pi",
        "selfhosted photo",
        "kubernets",
        "promethus",
        "webrct",
        "ytdlp",
        "deblote",
        "one two three four five six seven eight",
    ] {
        let began = std::time::Instant::now();
        let answer = discover(&list, &q(s));
        let spent = began.elapsed();
        let results = answer["results"].as_array().unwrap();
        println!(
            "{s} [{spent:?}] total={} relaxed={}: {}",
            answer["total"],
            answer["relaxed"],
            results.iter().take(8).map(|r| r["repository"].as_str().unwrap()).collect::<Vec<_>>().join(" ")
        );
    }
    println!("index with the spelling vocabulary: {} KB", list.index().bytes() / 1024);
}
