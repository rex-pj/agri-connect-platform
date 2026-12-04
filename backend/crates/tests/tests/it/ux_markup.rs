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

use crate::ux_css::{muted_or_outline_contrast, DESKTOP_PX, PHONE_PX};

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

/// Whether an element hides its content from a sighted visitor at the
/// narrowest width: `d-none` (also with a wider `d-sm-inline`, `d-lg-inline`
/// …), `visually-hidden`, `aria-hidden="true"` or `hidden`.
fn hides_content(e: &scraper::node::Element) -> bool {
    e.classes().any(|c| c == "d-none" || c == "visually-hidden")
        || e.attr("aria-hidden") == Some("true")
        || e.attr("hidden").is_some()
}

/// The text of `el` a sighted visitor reads at every width: its text
/// nodes, less those inside a descendant that hides its content
/// (`hides_content`), whitespace collapsed.
pub(crate) fn visible_text(el: &ElementRef) -> String {
    let mut out = String::new();
    for node in el.descendants() {
        let Some(text) = node.value().as_text() else {
            continue;
        };
        let hidden = node
            .ancestors()
            .take_while(|a| a.id() != el.id())
            .filter_map(|a| a.value().as_element())
            .any(hides_content);
        if !hidden {
            out.push_str(text);
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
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

    // UX-A-02 (hover): a control with no visible text at the narrowest
    // width (an icon, words only from `sm` up, words only for screen
    // readers) has a `title`, so a mouse user learns what it is. A
    // decorative duplicate link (`aria-hidden`, `tabindex="-1"`) is left out.
    let hinted = Selector::parse("a[href], button, summary").unwrap();
    for el in doc.select(&hinted) {
        if el.value().attr("aria-hidden") == Some("true")
            || el.value().attr("tabindex") == Some("-1")
        {
            continue;
        }
        if visible_text(&el).is_empty() && !attr_set(&el, "title") {
            problems.push(format!(
                "UX-A-02 no visible text and no title: {}",
                snippet(&el)
            ));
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

/// UX-A-06: one `h1`, and no heading level skipped (an `h3` straight after
/// an `h1`, or a first heading below `h1`).
fn heading_problems(doc: &Html) -> Vec<String> {
    let sel = Selector::parse("h1, h2, h3, h4, h5, h6").unwrap();
    let headings: Vec<(u8, String)> = doc
        .select(&sel)
        .map(|h| {
            let level = h.value().name()[1..].parse().unwrap();
            let text: String = h.text().collect::<Vec<_>>().join(" ");
            let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            (level, text.chars().take(60).collect())
        })
        .collect();
    let mut problems = Vec::new();
    let h1 = headings.iter().filter(|(l, _)| *l == 1).count();
    if h1 != 1 {
        problems.push(format!("UX-A-06 {h1} h1 (one expected)"));
    }
    let mut prev = 0u8;
    for (level, text) in &headings {
        if *level > prev + 1 {
            let after = if prev == 0 {
                "as the first heading".to_owned()
            } else {
                format!("after an h{prev}")
            };
            problems.push(format!("UX-A-06 h{level} \"{text}\" {after}"));
        }
        prev = *level;
    }
    problems
}

fn with_english(cookie: Option<&str>) -> String {
    match cookie {
        Some(c) => format!("{c}; lang=en"),
        None => "lang=en".to_owned(),
    }
}

/// Reads one page per route shape reachable from `crawl.start`: each page's
/// url and HTML, in the order read.
async fn visit(e: &Env, crawl: &Crawl) -> Vec<(String, String)> {
    let mut queue = VecDeque::from([crawl.start.to_owned()]);
    let mut seen = HashSet::from([shape(crawl.start)]);
    let mut pages = Vec::new();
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
        let html = body_text(res).await;
        for link in page_links(&Html::parse_document(&html)) {
            if pages.len() + 1 + queue.len() >= MAX_PAGES_PER_CRAWL {
                break;
            }
            if seen.insert(shape(&link)) {
                queue.push_back(link);
            }
        }
        pages.push((url, html));
    }
    pages
}

/// Reads one page per route shape reachable from `crawl.start`; returns the
/// shapes read, the largest page (bytes, url) and every problem found.
async fn run(e: &Env, crawl: &Crawl) -> (usize, (usize, String), Vec<String>) {
    let pages = visit(e, crawl).await;
    let mut problems = Vec::new();
    let mut largest = (0, String::new());
    for (url, html) in &pages {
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
        let doc = Html::parse_document(html);
        problems.extend(
            markup_problems(&doc)
                .into_iter()
                .chain(heading_problems(&doc))
                .map(|p| format!("[{}] {url}: {p}", crawl.who)),
        );

        // UX-A-05: the same page renders in English.
        let english = send(
            &e.router,
            get_page(url, Some(&with_english(crawl.cookie.as_deref()))),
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
    }
    (pages.len(), largest, problems)
}

/// Every feature on, as an admin sets them on the settings page.
pub(crate) async fn open_every_feature(e: &Env, admin: &str) {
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

    // Named for a screen reader but with nothing to read on hover: an icon,
    // words shown only from `sm` / `lg` up, words only for screen readers,
    // an `aria-hidden` sign, a blank title; a link, a button and a summary.
    for control in [
        r#"<button aria-label="Xoá"><i class="fa-solid fa-trash"></i></button>"#,
        r#"<a href="/loc" aria-label="Lọc"><i class="fa-solid fa-filter"></i><span class="d-none d-sm-inline">Lọc</span></a>"#,
        r#"<a href="/loc"><i class="fa-solid fa-filter"></i><span class="d-none d-lg-inline">Lọc</span></a>"#,
        r#"<button><i class="fa-solid fa-share"></i><span class="visually-hidden">Chia sẻ</span></button>"#,
        r#"<summary aria-label="Thêm"><span aria-hidden="true">⋯</span></summary>"#,
        r#"<a href="/back" aria-label="Về" title=" "><i class="fa-solid fa-arrow-left"></i></a>"#,
    ] {
        let page = Html::parse_document(&format!(
            r#"<html><head><title>T</title><meta name="description" content="d"></head><body>{control}</body></html>"#
        ));
        let found = markup_problems(&page).join("\n");
        assert!(
            found.contains("UX-A-02 no visible text and no title"),
            "a textless control without a title passed: {control}\n{found}"
        );
    }

    let good = Html::parse_document(
        r#"<html><head><title>T</title><meta name="description" content="d"></head><body>
            <label for="q">Tìm</label><input id="q" name="q">
            <label><input type="checkbox" name="c"> Có</label>
            <img src="/x.png" alt=""><a href="/a">A</a>
            <button aria-label="Xoá" title="Xoá"><i class="fa-solid fa-trash"></i></button>
            <a href="/loc" aria-label="Lọc" title="Lọc"><i class="fa-solid fa-filter"></i><span class="d-none d-sm-inline">Lọc</span></a>
            <a href="/loc"><i class="fa-solid fa-filter"></i><span class="d-sm-none">Lọc</span></a>
            <details><summary title="Thêm" aria-label="Thêm"><span aria-hidden="true">⋯</span></summary></details>
            <details><summary>Bộ lọc</summary></details>
            <a href="/p" tabindex="-1" aria-hidden="true"><img src="/p.png" alt=""></a>
            <a href="/q" tabindex="-1" aria-label="Ảnh"><i class="fa-solid fa-image"></i></a>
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

/// F7 (bug fix-ux-audit-batch2, UX-A-06): the farmer's browse pages have one
/// `h1` and never skip a heading level, in Vietnamese and in English, with
/// the demo data loaded and every feature on: home, the search page with
/// results, the services and supplies lists and one category page of each,
/// and the providers list. (The crawl above checks every other page too.)
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_7_browse_pages_have_one_h1_and_skip_no_heading_level() {
    // The check itself finds what it must, and passes a good outline.
    let bad = Html::parse_document("<body><h2>A</h2><h1>B</h1><h3>C</h3><h1>D</h1></body>");
    let found = heading_problems(&bad).join("\n");
    for p in [
        "2 h1",
        "h2 \"A\" as the first heading",
        "h3 \"C\" after an h1",
    ] {
        assert!(found.contains(p), "{p} not found in:\n{found}");
    }
    let good = Html::parse_document("<body><h1>A</h1><h2>B</h2><h3>C</h3><h2>D</h2></body>");
    assert_eq!(heading_problems(&good), Vec::<String>::new());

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

    let read = |url: String, cookie: Option<String>| {
        let e = &e;
        async move {
            let res = send(&e.router, get_page(&url, cookie.as_deref())).await;
            assert_eq!(res.status(), StatusCode::OK, "{url}");
            body_text(res).await
        }
    };
    // One category page of each kind, as the home page links them.
    let home = read("/".to_owned(), None).await;
    let first_link = |prefix: &str| {
        let doc = Html::parse_document(&home);
        page_links(&doc)
            .into_iter()
            .find(|h| h.starts_with(prefix))
            .unwrap_or_else(|| panic!("no link to {prefix} on the home page"))
    };
    let pages = [
        "/".to_owned(),
        "/search?q=ph%C3%A2n+b%C3%B3n".to_owned(),
        "/services".to_owned(),
        first_link("/services/category/"),
        "/supplies".to_owned(),
        first_link("/supplies/category/"),
        "/providers".to_owned(),
    ];
    let mut problems = Vec::new();
    for url in &pages {
        for lang in [None, Some("lang=en".to_owned())] {
            let html = read(url.clone(), lang.clone()).await;
            let tag = if lang.is_some() { "en" } else { "vi" };
            problems.extend(
                heading_problems(&Html::parse_document(&html))
                    .into_iter()
                    .map(|p| format!("{tag} {url}: {p}")),
            );
        }
    }
    e.cleanup().await;
    assert!(
        problems.is_empty(),
        "{} heading problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// F11 (bug fix-ux-audit-batch3, UX-B-04): every text in the muted colour
/// (`--muted`) and every label of an outline button
/// (`btn-outline-secondary`, `-success`, `-danger`) reads at 4.5:1 (3:1
/// when large) against the background it is drawn on, at 360 and 1280 px,
/// on every page a visitor, a provider and an admin reach (the crawl above,
/// plus the provider's account page with its sign-out button), with the
/// demo data loaded and every feature on. Colours and backgrounds come from
/// the stylesheet model (`ux_css::muted_or_outline_contrast`): the nearest
/// background colour around the text, the tinted page and admin
/// backgrounds included; text on a gradient or an image is left out.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_muted_and_outline_text_reads_at_4_5_to_1_on_its_background() {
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
            budget: false,
        },
        Crawl {
            who: "provider",
            cookie: Some(provider.clone()),
            start: "/provider/dashboard",
            budget: false,
        },
        Crawl {
            who: "provider",
            cookie: Some(provider),
            start: "/account",
            budget: false,
        },
        Crawl {
            who: "admin",
            cookie: Some(admin),
            start: "/admin/dashboard",
            budget: false,
        },
    ];
    let text = Selector::parse("body *").unwrap();
    // One line per text found short, with the pages it is on.
    let mut problems: std::collections::BTreeMap<String, BTreeSet<String>> = Default::default();
    for crawl in &crawls {
        for (url, html) in visit(&e, crawl).await {
            let doc = Html::parse_document(&html);
            for el in doc.select(&text) {
                for width in [PHONE_PX, DESKTOP_PX] {
                    if let Some(p) = muted_or_outline_contrast(el, width) {
                        problems.entry(p).or_default().insert(format!(
                            "[{}] {} at {width} px",
                            crawl.who,
                            shape(&url)
                        ));
                    }
                }
            }
        }
    }
    e.cleanup().await;
    let lines: Vec<String> = problems
        .iter()
        .map(|(p, pages)| {
            let first = pages.iter().next().unwrap();
            format!("{p}; on {} pages and widths, e.g. {first}", pages.len())
        })
        .collect();
    assert!(
        lines.is_empty(),
        "{} muted or outline texts under the contrast they need:
{}",
        lines.len(),
        lines.join(
            "
"
        )
    );
}
