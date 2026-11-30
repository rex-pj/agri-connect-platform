//! UX markup checks (the dev-workflow UX checklist, level A) over every page
//! a visitor, a provider and an admin reach by following links from their
//! start page, with the demo data loaded and every feature on: each field
//! has a label, each image an `alt`, each icon-only control a name, no
//! `href="#"` stands in for an action, each page has a title and either a
//! description or `noindex`, each renders in English too, and a farmer's
//! pages stay under the HTML budget.
//!
//! One page per route shape is read (ids and slugs folded, query values
//! dropped), so the crawl stays bounded as the demo data grows.
//! Database tests need TEST_DATABASE_URL and `--include-ignored`.

use std::collections::{BTreeSet, HashSet, VecDeque};

use application::features::Feature;
use axum::http::{header, StatusCode};
use integration_tests::{
    body_text, env_with_origin, features_form, first_admin, get_page, load_admin_units, post_form,
    register_provider, send, sign_in, Env,
};
use scraper::{ElementRef, Html, Selector};

/// The most HTML a farmer's page may weigh: they are on low-end phones on a
/// weak signal. CSS, scripts and images are cached; the page is not. Set
/// from the numbers: the heaviest (the home page with the demo data) was
/// 44.5 KB when this was written.
const PAGE_HTML_BUDGET_BYTES: usize = 64 * 1024;

/// The most route shapes one crawl reads, so a link explosion cannot make the
/// test run for ever.
const MAX_PAGES_PER_CRAWL: usize = 300;

/// Links that are not pages to read: assets, files, tiles, the JSON API,
/// downloads, and the session's own end.
const NOT_PAGES: &[&str] = &[
    "/static/",
    "/files/",
    "/map/",
    "/api/",
    "/logout",
    "/admin/logout",
    "/favicon",
];

struct Crawl {
    who: &'static str,
    cookie: Option<String>,
    start: &'static str,
    /// Whether the budget applies (the farmer's pages only).
    budget: bool,
}

/// `/services/12/phun-thuoc?page=2&sort=x` → `/services/:id/:slug?page&sort`.
fn shape(url: &str) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut out = Vec::new();
    let mut after_id = false;
    for seg in path.split('/') {
        if !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()) {
            out.push(":id");
            after_id = true;
        } else if after_id && !seg.is_empty() && !["edit", "contracts"].contains(&seg) {
            out.push(":slug");
            after_id = false;
        } else {
            out.push(seg);
            after_id = false;
        }
    }
    let keys: BTreeSet<&str> = query
        .split('&')
        .filter_map(|kv| kv.split('=').next())
        .filter(|k| !k.is_empty())
        .collect();
    let keys: Vec<&str> = keys.into_iter().collect();
    format!("{}?{}", out.join("/"), keys.join("&"))
}

/// Every local page link of a page, `&amp;` decoded, the fragment dropped.
fn page_links(doc: &Html) -> Vec<String> {
    let a = Selector::parse("a[href]").unwrap();
    doc.select(&a)
        .filter_map(|el| el.value().attr("href"))
        .filter(|h| h.starts_with('/') && !h.starts_with("//"))
        .map(|h| h.split('#').next().unwrap_or(h).to_owned())
        .filter(|h| !h.is_empty() && !NOT_PAGES.iter().any(|p| h.starts_with(p)))
        .filter(|h| !h.ends_with(".csv"))
        .collect()
}

fn attr_set(el: &ElementRef, name: &str) -> bool {
    el.value().attr(name).is_some_and(|v| !v.trim().is_empty())
}

fn has_label_ancestor(el: &ElementRef) -> bool {
    el.ancestors()
        .filter_map(|n| n.value().as_element())
        .any(|e| e.name() == "label")
}

/// A short, single-line picture of an element for a failure message.
fn snippet(el: &ElementRef) -> String {
    let html = el.html();
    let one_line: String = html.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(140).collect()
}

/// The level A problems of one page.
fn markup_problems(doc: &Html) -> Vec<String> {
    let mut problems = Vec::new();

    // UX-A-01: every field has a label.
    let labelled: HashSet<String> = doc
        .select(&Selector::parse("label[for]").unwrap())
        .filter_map(|l| l.value().attr("for").map(str::to_owned))
        .collect();
    let fields = Selector::parse("input, select, textarea").unwrap();
    for el in doc.select(&fields) {
        let kind = el.value().attr("type").unwrap_or("text");
        if el.value().name() == "input"
            && ["hidden", "submit", "button", "reset", "image"].contains(&kind)
        {
            continue;
        }
        let named = attr_set(&el, "aria-label")
            || attr_set(&el, "aria-labelledby")
            || has_label_ancestor(&el)
            || el
                .value()
                .attr("id")
                .is_some_and(|id| labelled.contains(id));
        if !named {
            problems.push(format!("UX-A-01 field without a label: {}", snippet(&el)));
        }
    }

    // UX-A-02: images have alt; icon-only controls have a name.
    for el in doc.select(&Selector::parse("img").unwrap()) {
        if el.value().attr("alt").is_none() {
            problems.push(format!("UX-A-02 image without alt: {}", snippet(&el)));
        }
    }
    let controls = Selector::parse("a[href], button").unwrap();
    let named_img = Selector::parse("img[alt]").unwrap();
    for el in doc.select(&controls) {
        if el.value().attr("aria-hidden") == Some("true") {
            continue;
        }
        let text = el.text().collect::<String>();
        let named = !text.trim().is_empty()
            || attr_set(&el, "aria-label")
            || attr_set(&el, "aria-labelledby")
            || attr_set(&el, "title")
            || el.select(&named_img).any(|img| attr_set(&img, "alt"));
        if !named {
            problems.push(format!("UX-A-02 control without a name: {}", snippet(&el)));
        }
    }

    // UX-A-03: no `href="#"` stands in for an action.
    for el in doc.select(&Selector::parse(r##"a[href="#"]"##).unwrap()) {
        problems.push(format!("UX-A-03 href=\"#\" as an action: {}", snippet(&el)));
    }

    // UX-A-04: a title, and a description or noindex.
    let title = doc
        .select(&Selector::parse("title").unwrap())
        .next()
        .map(|t| t.text().collect::<String>())
        .unwrap_or_default();
    if title.trim().is_empty() {
        problems.push("UX-A-04 no title".to_owned());
    }
    let described = doc
        .select(&Selector::parse(r#"meta[name="description"]"#).unwrap())
        .any(|m| attr_set(&m, "content"));
    let noindex = doc
        .select(&Selector::parse(r#"meta[name="robots"]"#).unwrap())
        .any(|m| {
            m.value()
                .attr("content")
                .is_some_and(|c| c.contains("noindex"))
        });
    if !described && !noindex {
        problems.push("UX-A-04 neither a meta description nor noindex".to_owned());
    }
    problems
}

fn with_english(cookie: Option<&str>) -> String {
    match cookie {
        Some(c) => format!("{c}; lang=en"),
        None => "lang=en".to_owned(),
    }
}

/// Reads one page per route shape reachable from `crawl.start`; returns the
/// shapes read, the largest page (bytes, url) and every problem found.
async fn run(e: &Env, crawl: &Crawl) -> (usize, (usize, String), Vec<String>) {
    let mut queue = VecDeque::from([crawl.start.to_owned()]);
    let mut seen = HashSet::from([shape(crawl.start)]);
    let mut problems = Vec::new();
    let mut largest = (0, String::new());
    let mut read = 0;
    while let Some(url) = queue.pop_front() {
        let res = send(&e.router, get_page(&url, crawl.cookie.as_deref())).await;
        let html_page = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html"));
        if res.status() != StatusCode::OK || !html_page {
            continue;
        }
        read += 1;
        let html = body_text(res).await;
        if crawl.budget && html.len() > largest.0 {
            largest = (html.len(), url.clone());
        }
        if crawl.budget && html.len() > PAGE_HTML_BUDGET_BYTES {
            problems.push(format!(
                "[{}] {url}: UX-A-07 {} bytes, over the {PAGE_HTML_BUDGET_BYTES}-byte budget",
                crawl.who,
                html.len()
            ));
        }
        let doc = Html::parse_document(&html);
        problems.extend(
            markup_problems(&doc)
                .into_iter()
                .map(|p| format!("[{}] {url}: {p}", crawl.who)),
        );

        // UX-A-05: the same page renders in English.
        let english = send(
            &e.router,
            get_page(&url, Some(&with_english(crawl.cookie.as_deref()))),
        )
        .await;
        let status = english.status();
        let english = body_text(english).await;
        if status != StatusCode::OK || !english.contains(r#"<html lang="en""#) {
            problems.push(format!(
                "[{}] {url}: UX-A-05 the English page answers {status} or is not English",
                crawl.who
            ));
        }

        for link in page_links(&doc) {
            if read + queue.len() >= MAX_PAGES_PER_CRAWL {
                break;
            }
            if seen.insert(shape(&link)) {
                queue.push_back(link);
            }
        }
    }
    (read, largest, problems)
}

/// Every feature on, as an admin sets them on the settings page.
async fn open_every_feature(e: &Env, admin: &str) {
    let mut pairs = vec![("access.registration_open", "true")];
    pairs.extend(Feature::ALL.iter().map(|f| (f.setting_key(), "on")));
    let res = send(
        &e.router,
        post_form("/admin/settings", &features_form(&pairs), Some(admin)),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER, "every feature on");
}

#[test]
fn a_route_shape_folds_ids_slugs_and_query_values() {
    assert_eq!(
        shape("/services/12/phun-thuoc?page=2&sort=price"),
        "/services/:id/:slug?page&sort"
    );
    assert_eq!(
        shape("/provider/supplies/7/edit"),
        "/provider/supplies/:id/edit?"
    );
    assert_eq!(shape("/"), "/?");
}

#[test]
fn markup_problems_are_found_and_good_markup_passes() {
    let bad = Html::parse_document(
        r##"<html><head></head><body>
            <input name="q"><img src="/x.png"><a href="#">x</a>
            <button><i class="fa-solid fa-trash"></i></button></body></html>"##,
    );
    let found = markup_problems(&bad).join("\n");
    for id in [
        "UX-A-01",
        "UX-A-02 image",
        "UX-A-02 control",
        "UX-A-03",
        "UX-A-04 no title",
    ] {
        assert!(found.contains(id), "{id} not found in:\n{found}");
    }
    let good = Html::parse_document(
        r#"<html><head><title>T</title><meta name="description" content="d"></head><body>
            <label for="q">Tìm</label><input id="q" name="q">
            <label><input type="checkbox" name="c"> Có</label>
            <img src="/x.png" alt=""><a href="/a">A</a>
            <button aria-label="Xoá"><i class="fa-solid fa-trash"></i></button>
            <input type="hidden" name="h"></body></html>"#,
    );
    assert_eq!(markup_problems(&good), Vec::<String>::new());
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn every_page_a_visitor_provider_or_admin_reaches_passes_the_markup_checks() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let actor = first_admin(&e.state).await;
    e.state
        .usecases
        .setup
        .load_demo(&actor)
        .await
        .unwrap_or_else(|err| panic!("{err}"));
    let admin = sign_in(&e, "quantri", "matkhau123").await;
    open_every_feature(&e, &admin).await;
    register_provider(&e.state, "vuonmot", "0912000444").await;
    let provider = sign_in(&e, "vuonmot", "matkhau123").await;

    let crawls = [
        Crawl {
            who: "visitor",
            cookie: None,
            start: "/",
            budget: true,
        },
        Crawl {
            who: "provider",
            cookie: Some(provider),
            start: "/provider/dashboard",
            budget: false,
        },
        Crawl {
            who: "admin",
            cookie: Some(admin),
            start: "/admin/dashboard",
            budget: false,
        },
    ];
    let mut problems = Vec::new();
    for crawl in &crawls {
        let (read, (bytes, url), found) = run(&e, crawl).await;
        println!(
            "{}: {read} route shapes read; largest page {bytes} bytes ({url})",
            crawl.who
        );
        assert!(read > 5, "the {} crawl read only {read} pages", crawl.who);
        problems.extend(found);
    }
    e.cleanup().await;
    assert!(
        problems.is_empty(),
        "{} markup problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
