//! Hover hints (bug fix-tooltips, audit 2026-12-04-ux-2): what a mouse user
//! hovers says what it is. Text cut short carries its full value in
//! `title`; a figure, badge or state that needs a definition has words and
//! a `title`; a disabled control says why; the provider area's way back is
//! worded; vendor widgets speak the page's language. The textless-control
//! rule itself is the crawl's (`ux_markup::markup_problems`).
//!
//! Database tests need TEST_DATABASE_URL and `--include-ignored`.

use std::{fs, path::Path};

use application::inputs::ContactInput;
use axum::http::StatusCode;
use chrono::{Duration, NaiveDate};
use integration_tests::{
    body_text, categories_of, create_product, email_of, env_with_origin, first_admin, get_page,
    load_admin_units, post_form, send, sign_in, with_product_category, Env, CLIENT,
};
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use sea_orm::{ConnectionTrait, Statement};

use crate::demand::provider_at_cai_lay;
use crate::ux_markup::{open_every_feature, visible_text};

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap()
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn snippet(el: &ElementRef) -> String {
    norm(&el.html()).chars().take(200).collect()
}

fn title_of(el: &ElementRef) -> Option<String> {
    el.value().attr("title").map(norm).filter(|t| !t.is_empty())
}

async fn scalar(e: &Env, sql: &str) -> String {
    e.t.db
        .query_one(Statement::from_string(
            e.t.db.get_database_backend(),
            sql.to_owned(),
        ))
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("no row: {sql}"))
        .try_get("", "v")
        .unwrap()
}

async fn page(e: &Env, url: &str, cookie: Option<&str>) -> String {
    let res = send(&e.router, get_page(url, cookie)).await;
    assert_eq!(res.status(), StatusCode::OK, "{url}");
    body_text(res).await
}

/// The demo data, the provinces and wards, every feature on; the admin's
/// session.
async fn demo_env() -> (Env, String) {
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
    (e, admin)
}

/// The JSON API token of the provider `who` (`register_provider`).
async fn api_token(e: &Env, who: &str) -> String {
    e.state
        .usecases
        .auth
        .login(email_of(who), "matkhau123".into(), CLIENT)
        .await
        .unwrap_or_else(|err| panic!("login: {err}"))
        .token
}

async fn cai_lay(e: &Env) -> String {
    scalar(
        e,
        "SELECT id::text AS v FROM locations WHERE label = 'Cai Lậy, Đồng Tháp'",
    )
    .await
}

/// Whether `el`, one of its descendants, or the link it sits in carries a
/// `title` holding `text` whole.
fn titled_with(el: &ElementRef, text: &str) -> bool {
    let own = std::iter::once(*el).chain(el.descendants().filter_map(ElementRef::wrap));
    let link = el
        .ancestors()
        .filter_map(ElementRef::wrap)
        .filter(|a| a.value().name() == "a");
    own.chain(link)
        .filter_map(|x| title_of(&x))
        .any(|t| t.contains(text))
}

/// Rule 2: every piece of text cut to one line (`text-truncate`) or clamped
/// (the product, article and featured-article titles) carries its full
/// value in a `title`, on itself, inside it, or on the link it sits in.
fn cut_text_problems(html: &str, url: &str) -> (usize, Vec<String>) {
    let doc = Html::parse_document(html);
    let cut =
        sel(".text-truncate, .product-card__name, .article-card__title, .article-feature__title");
    let mut seen = 0;
    let mut problems = Vec::new();
    for el in doc.select(&cut) {
        let text = visible_text(&el);
        if text.is_empty() {
            continue;
        }
        seen += 1;
        if !titled_with(&el, &text) {
            problems.push(format!(
                "{url}: cut \"{text}\" has no title: {}",
                snippet(&el)
            ));
        }
    }
    (seen, problems)
}

/// T8: the provider area's pages lead back to the dashboard with a worded
/// link (as the public detail pages do), not an icon-only round arrow.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_1_provider_pages_lead_back_with_a_worded_link() {
    let (e, _admin) = demo_env().await;
    let (_, service, _) = provider_at_cai_lay(&e, "vuonmot", "0912000444").await;
    let cookie = sign_in(&e, "vuonmot", "matkhau123").await;
    let token = api_token(&e, "vuonmot").await;
    let product = create_product(
        &e,
        &token,
        &with_product_category(&e, r#"{"name":"Phân bón NPK 20-20-15"}"#).await,
    )
    .await;

    let urls = [
        "/provider/inquiries".to_owned(),
        "/provider/jobs".to_owned(),
        "/provider/reviews".to_owned(),
        "/provider/services/new".to_owned(),
        format!("/provider/services/{service}/edit"),
        "/provider/supplies/new".to_owned(),
        format!("/provider/supplies/{product}/edit"),
    ];
    let back = sel(r#"a[href^="/provider/dashboard"]"#);
    let arrow = sel(".fa-arrow-left");
    let avatar = sel("a.acct-avatar");
    let mut problems = Vec::new();
    for url in &urls {
        let html = page(&e, url, Some(&cookie)).await;
        let doc = Html::parse_document(&html);
        let backs: Vec<ElementRef> = doc
            .select(&back)
            .filter(|a| a.select(&arrow).next().is_some())
            .collect();
        if backs.is_empty() {
            problems.push(format!("{url}: no back link to the dashboard"));
        }
        for a in backs {
            if visible_text(&a).is_empty() {
                problems.push(format!(
                    "{url}: the back link has no words: {}",
                    snippet(&a)
                ));
            }
        }
        for a in doc.select(&avatar) {
            if visible_text(&a).is_empty() {
                problems.push(format!("{url}: an icon-only round link: {}", snippet(&a)));
            }
        }
    }
    e.cleanup().await;
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T9, T12: the cards' names, categories, sellers, places and distances,
/// and the clamped product and article titles carry their full value in a
/// `title`: the service, supply and provider lists, a near-me page, the
/// articles and the home page.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_2_cut_names_on_cards_carry_their_full_value() {
    let (e, _admin) = demo_env().await;
    let near = format!("/explore?location_id={}", cai_lay(&e).await);
    let mut problems = Vec::new();
    for url in [
        "/services",
        "/supplies",
        "/providers",
        near.as_str(),
        "/articles",
        "/",
    ] {
        let html = page(&e, url, None).await;
        let (seen, found) = cut_text_problems(&html, url);
        assert!(seen > 0, "{url}: no cut text to check");
        problems.extend(found);
    }
    e.cleanup().await;
    assert!(
        problems.is_empty(),
        "{} cut texts without their full value on hover:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// T10: the price lines' crop and area, cut to one line, carry their full
/// value in a `title`: the price board and the home strip.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_3_price_lines_carry_their_full_crop_and_area() {
    let (e, _admin) = demo_env().await;
    let mut problems = Vec::new();
    for url in ["/prices", "/"] {
        let html = page(&e, url, None).await;
        let doc = Html::parse_document(&html);
        let lines: Vec<String> = doc.select(&sel(".price-line")).map(|l| l.html()).collect();
        assert!(!lines.is_empty(), "{url}: no price line");
        let (_, found) = cut_text_problems(&lines.join(""), url);
        problems.extend(found);
    }
    e.cleanup().await;
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T11: the provider's dashboard lists its supplies' and services' names
/// cut to one line, with the full name in a `title`.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_4_dashboard_names_carry_their_full_value() {
    let (e, _admin) = demo_env().await;
    provider_at_cai_lay(&e, "vuonmot", "0912000444").await;
    let token = api_token(&e, "vuonmot").await;
    create_product(
        &e,
        &token,
        &with_product_category(
            &e,
            r#"{"name":"Phân bón hữu cơ vi sinh Sông Gianh bao 50 kg loại đặc biệt cho sầu riêng"}"#,
        )
        .await,
    )
    .await;
    let cookie = sign_in(&e, "vuonmot", "matkhau123").await;
    let html = page(&e, "/provider/dashboard", Some(&cookie)).await;
    e.cleanup().await;
    assert!(
        html.contains("Sông Gianh bao 50 kg"),
        "the supply is listed"
    );
    let (seen, problems) = cut_text_problems(&html, "/provider/dashboard");
    assert!(seen >= 2, "the supply and the service names are cut texts");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T13, T14: the demand report's "Senders" column says what it counts, and
/// each week column, which shows only its first day, names the whole week
/// (its first and last day) on hover.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_5_demand_table_explains_senders_and_each_week() {
    let (e, admin) = demo_env().await;
    let html = page(&e, "/admin/demand", Some(&admin)).await;
    e.cleanup().await;
    let doc = Html::parse_document(&html);
    let mut problems = Vec::new();

    let senders: Vec<ElementRef> = doc
        .select(&sel("thead th"))
        .filter(|th| visible_text(th) == "Người gửi")
        .collect();
    assert!(!senders.is_empty(), "the Senders column");
    for th in senders {
        let ok = th
            .descendants()
            .filter_map(ElementRef::wrap)
            .filter_map(|x| title_of(&x))
            .any(|t| t != "Người gửi");
        if !ok {
            problems.push(format!(
                "Senders has no explanation on hover: {}",
                snippet(&th)
            ));
        }
    }

    let weeks: Vec<ElementRef> = doc
        .select(&sel("thead th"))
        .filter(|th| th.select(&sel("time[datetime]")).next().is_some())
        .collect();
    assert!(!weeks.is_empty(), "the week columns");
    for th in weeks {
        let day = th
            .select(&sel("time[datetime]"))
            .next()
            .unwrap()
            .value()
            .attr("datetime")
            .unwrap();
        let start = NaiveDate::parse_from_str(&day[..10], "%Y-%m-%d").unwrap();
        let end = start + Duration::days(6);
        let (first, last) = (
            start.format("%d/%m").to_string(),
            end.format("%d/%m").to_string(),
        );
        let ok = th
            .descendants()
            .filter_map(ElementRef::wrap)
            .filter_map(|x| title_of(&x))
            .any(|t| t.contains(&first) && t.contains(&last));
        if !ok {
            problems.push(format!(
                "week {first} has no title naming {first} to {last}: {}",
                snippet(&th)
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T15: the admin dashboard's "Steady" badge says what steady means on
/// hover (the demo's Đồng Tháp is steady).
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_6_steady_badge_says_what_steady_means() {
    let (e, admin) = demo_env().await;
    let html = page(&e, "/admin/dashboard", Some(&admin)).await;
    e.cleanup().await;
    let doc = Html::parse_document(&html);
    let badges: Vec<ElementRef> = doc
        .select(&sel(".badge"))
        .filter(|b| visible_text(b) == "Đều đặn")
        .collect();
    assert!(!badges.is_empty(), "a steady area's badge");
    for b in badges {
        assert!(
            title_of(&b).is_some_and(|t| t != "Đều đặn"),
            "the steady badge has no definition on hover: {}",
            snippet(&b)
        );
    }
}

/// T16: on a near-me page with sponsored providers, the "Sponsored" pill
/// says what it means on hover, and the sponsored block has a short visible
/// line saying it too (farmers are on phones).
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_7_sponsored_pill_is_explained_on_hover_and_on_a_phone() {
    let (e, _admin) = demo_env().await;
    let ids: Vec<i32> =
        e.t.db
            .query_all(Statement::from_string(
                e.t.db.get_database_backend(),
                "SELECT id FROM locations WHERE is_active ORDER BY id".to_owned(),
            ))
            .await
            .unwrap()
            .iter()
            .map(|r| r.try_get::<i32>("", "id").unwrap())
            .collect();
    let mut found = None;
    for id in ids {
        let url = format!("/explore?location_id={id}");
        let html = page(&e, &url, None).await;
        if html.contains(">Tài trợ<") {
            found = Some((url, html));
            break;
        }
    }
    e.cleanup().await;
    let (url, html) = found.expect("a near-me page with sponsored providers");
    let doc = Html::parse_document(&html);
    let pill = doc
        .select(&sel(".badge"))
        .find(|b| visible_text(b) == "Tài trợ")
        .expect("the pill");
    assert!(
        title_of(&pill).is_some_and(|t| t != "Tài trợ"),
        "{url}: the pill has no explanation on hover: {}",
        snippet(&pill)
    );
    // The block the pill heads: the nearest ancestor holding the cards.
    let block = pill
        .ancestors()
        .filter_map(ElementRef::wrap)
        .find(|a| a.select(&sel("article")).next().is_some())
        .expect("the sponsored block");
    let mut words = visible_text(&block);
    for card in block.select(&sel("article")) {
        words = words.replacen(&visible_text(&card), "", 1);
    }
    let words = norm(&words.replacen("Tài trợ", "", 1));
    assert!(
        !words.is_empty(),
        "{url}: the sponsored block says nothing but the pill on a phone"
    );
}

/// T17: a price older than `PRICE_STALE_DAYS` is not told by its fading
/// alone: its line has a `title` saying so and words for screen readers
/// that a fresh line has not.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_8_stale_price_is_said_not_only_faded() {
    let (e, _admin) = demo_env().await;
    let area = cai_lay(&e).await;
    let crop = scalar(
        &e,
        &format!(
            "SELECT c.id::text AS v FROM crops c JOIN commodities m ON m.id = c.commodity_id \
             WHERE c.is_active AND m.is_active AND m.price_fresh_days >= 7 \
             AND NOT EXISTS (SELECT 1 FROM crop_prices p WHERE p.crop_id = c.id \
                             AND p.location_id = {area}) ORDER BY c.id LIMIT 1"
        ),
    )
    .await;
    let day = scalar(
        &e,
        "SELECT ((NOW() AT TIME ZONE 'UTC') + INTERVAL '7 hours' - INTERVAL '5 days')::date::text AS v",
    )
    .await;
    e.t.db
        .execute_unprepared(&format!(
            "INSERT INTO crop_prices (crop_id, location_id, observed_on, price_low, price_high) \
             VALUES ({crop}, {area}, '{day}', 30000, 32000)"
        ))
        .await
        .unwrap();
    let html = page(&e, "/prices", None).await;
    e.cleanup().await;
    let doc = Html::parse_document(&html);
    let stale = doc
        .select(&sel(&format!(r#"time[datetime="{day}"]"#)))
        .map(|el| {
            el.ancestors()
                .filter_map(ElementRef::wrap)
                .find(|a| a.value().name() == "li")
                .unwrap()
        })
        .next()
        .expect("the 5-day-old price on the board");
    let fresh_words: Vec<String> = doc
        .select(&sel(".price-line:not(.price-line--stale)"))
        .filter(|l| l.id() != stale.id())
        .flat_map(|l| {
            l.select(&sel(".visually-hidden"))
                .map(|v| norm(&v.text().collect::<String>()))
                .collect::<Vec<_>>()
        })
        .collect();
    let said = stale
        .select(&sel(".visually-hidden"))
        .map(|v| norm(&v.text().collect::<String>()))
        .any(|w| !w.is_empty() && !fresh_words.contains(&w));
    let titled = std::iter::once(stale)
        .chain(stale.descendants().filter_map(ElementRef::wrap))
        .filter(|x| x.value().name() != "time")
        .any(|x| title_of(&x).is_some());
    assert!(
        said && titled,
        "a stale price needs a title ({titled}) and words for screen readers ({said}): {}",
        snippet(&stale)
    );
}

/// T18: a card's compact rating count "(2)" says on hover that it counts
/// reviews.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_9_compact_rating_count_is_explained_on_hover() {
    let (e, _admin) = demo_env().await;
    let count = Regex::new(r"\((\d+)\)").unwrap();
    let mut seen = 0;
    let mut problems = Vec::new();
    for url in ["/providers", "/services"] {
        let html = page(&e, url, None).await;
        let doc = Html::parse_document(&html);
        for r in doc.select(&sel(".rating-line")) {
            let text = visible_text(&r);
            let Some(n) = count.captures(&text).map(|c| c[1].to_owned()) else {
                continue;
            };
            seen += 1;
            let ok = std::iter::once(r)
                .chain(r.descendants().filter_map(ElementRef::wrap))
                .filter_map(|x| title_of(&x))
                .any(|t| t.contains(&n) && t != format!("({n})"));
            if !ok {
                problems.push(format!("{url}: \"{text}\" has no title: {}", snippet(&r)));
            }
        }
    }
    e.cleanup().await;
    assert!(seen > 0, "no compact rating on the cards");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T19: the provider dashboard's count badges (new requests, open jobs,
/// reviews waiting) are named for screen readers and on hover, with their
/// number.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_10_dashboard_count_badges_are_named() {
    let (e, _admin) = demo_env().await;
    let (business, _, _) = provider_at_cai_lay(&e, "vuonmot", "0912000444").await;
    let ask = |phone: &'static str| ContactInput {
        business_id: business,
        topic: "Phun thuốc 2 ha".into(),
        requester_name: "Chú Tư".into(),
        requester_phone: phone.into(),
        note: None,
        service_id: None,
        product_id: None,
        client: String::new(),
    };
    // A request left new; another answered, whose farmer reviews.
    e.state
        .usecases
        .explore
        .contact_request(ask("0912345678"))
        .await
        .unwrap();
    let answered = e
        .state
        .usecases
        .explore
        .contact_request(ask("0987654321"))
        .await
        .unwrap()
        .id;
    let cookie = sign_in(&e, "vuonmot", "matkhau123").await;
    let res = send(
        &e.router,
        post_form(
            &format!("/provider/inquiries/{answered}/status"),
            &[("status", "contacted")],
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let business_id = business.to_string();
    let res = send(
        &e.router,
        post_form(
            "/reviews",
            &[
                ("business_id", business_id.as_str()),
                ("reviewer_name", "Chú Tư"),
                ("reviewer_phone", "0987654321"),
                ("rating", "5"),
                ("comment", "Phun kỹ, đúng hẹn"),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    // A job by Cai Lậy in the provider's category.
    let category = categories_of(&e, "service").await[0].0.to_string();
    let area = cai_lay(&e).await;
    let res = send(
        &e.router,
        post_form(
            "/jobs",
            &[
                ("category_id", category.as_str()),
                ("location_id", area.as_str()),
                ("description", "Phun thuoc 3 cong lua"),
                ("requester_name", "Chu Ba"),
                ("requester_phone", "0912340000"),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    let html = page(&e, "/provider/dashboard", Some(&cookie)).await;
    e.cleanup().await;
    let doc = Html::parse_document(&html);
    let mut problems = Vec::new();
    for href in ["/provider/inquiries", "/provider/jobs", "/provider/reviews"] {
        let link = doc
            .select(&sel(&format!(r#"a[href^="{href}"]"#)))
            .find(|a| a.select(&sel(".badge")).next().is_some())
            .unwrap_or_else(|| panic!("{href}: no count badge on the dashboard"));
        let badge = link.select(&sel(".badge")).next().unwrap();
        let n = visible_text(&badge);
        let label = badge
            .value()
            .attr("aria-label")
            .map(norm)
            .unwrap_or_default();
        let title = title_of(&badge).unwrap_or_default();
        if label.is_empty() || !title.contains(&n) || title == n {
            problems.push(format!(
                "{href}: the badge needs aria-label and a title with its number: {}",
                snippet(&badge)
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// T20: on a role's page, a permission the role may not be granted is
/// greyed with its reason on hover, and the page says it in a visible line.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_role_page_says_why_a_permission_cannot_be_granted() {
    let (e, admin) = demo_env().await;
    let roles = page(&e, "/admin/roles", Some(&admin)).await;
    let role_link = Regex::new(r#"href="(/admin/roles/\d+)""#).unwrap();
    let urls: Vec<String> = role_link
        .captures_iter(&roles)
        .map(|c| c[1].to_owned())
        .collect();
    let mut checked = 0;
    let mut problems = Vec::new();
    for url in urls {
        let html = page(&e, &url, Some(&admin)).await;
        let doc = Html::parse_document(&html);
        let body = visible_text(&doc.select(&sel("body")).next().unwrap());
        for input in doc.select(&sel(r#"input[type="checkbox"][disabled]"#)) {
            let in_locked_group = input
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|a| a.value().name() == "fieldset" && a.value().attr("disabled").is_some());
            if in_locked_group {
                continue;
            }
            checked += 1;
            let id = input.value().attr("id").unwrap_or_default();
            let row = input
                .ancestors()
                .filter_map(ElementRef::wrap)
                .next()
                .unwrap();
            let why = std::iter::once(input)
                .chain(std::iter::once(row))
                .chain(row.descendants().filter_map(ElementRef::wrap))
                .chain(doc.select(&sel(&format!(r#"label[for="{id}"]"#))))
                .find_map(|x| title_of(&x));
            match why {
                None => problems.push(format!("{url}: {id} greyed with no reason on hover")),
                Some(t) if !body.contains(&t) => problems.push(format!(
                    "{url}: {id}: the reason \"{t}\" is not said in a visible line"
                )),
                Some(_) => {}
            }
        }
    }
    e.cleanup().await;
    assert!(checked > 0, "no role page has a permission it may not take");
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn app_js() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("web/static/js/app.js");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The body of the method `name(` of app.js, up to its closing `},` at the
/// same indentation.
fn js_method(src: &str, head: &str) -> String {
    let start = src
        .find(head)
        .unwrap_or_else(|| panic!("app.js has no {head}"));
    let indent: String = src[..start]
        .rsplit('\n')
        .next()
        .unwrap()
        .chars()
        .take_while(|c| *c == ' ')
        .collect();
    let close = format!("\n{indent}}}");
    let end = src[start..].find(&close).map_or(src.len(), |i| start + i);
    src[start..end].to_owned()
}

/// T21 (no browser test in the suite: read from app.js): the features
/// tab's preview greys a bar's boxes once the bar is full, and sets each
/// greyed box's `title` to the reason (the room line), clearing it again.
#[test]
fn tc_12_a_box_greyed_for_a_full_bar_says_why_on_hover() {
    let room = js_method(&app_js(), "room(form, place, max) {");
    assert!(room.contains("box.disabled"), "room() greys the boxes");
    assert!(
        Regex::new(r"\.title\s*=").unwrap().is_match(&room),
        "room() greys the boxes of a full bar without saying why on hover:\n{room}"
    );
}

/// T22: the place map's zoom buttons speak the page's language: the
/// fieldset carries the zoom-in and zoom-out words in it (Vietnamese and
/// English differ), and the map is drawn with them (`zoomInTitle`,
/// `zoomOutTitle`), not Leaflet's English defaults.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_13_place_map_zoom_buttons_speak_the_page_language() {
    let (e, _admin) = demo_env().await;
    provider_at_cai_lay(&e, "vuonmot", "0912000444").await;
    let cookie = sign_in(&e, "vuonmot", "matkhau123").await;
    let vi = page(&e, "/provider/dashboard", Some(&cookie)).await;
    let en = page(
        &e,
        "/provider/dashboard",
        Some(&format!("{cookie}; lang=en")),
    )
    .await;
    e.cleanup().await;
    let words = |html: &str| -> (String, String) {
        let doc = Html::parse_document(html);
        let field = doc
            .select(&sel("fieldset[data-zoom-min]"))
            .next()
            .expect("the place map's fieldset");
        let find = |part: &str| {
            field
                .value()
                .attrs()
                .find(|(k, v)| k.starts_with("data-") && k.contains(part) && !v.trim().is_empty())
                .map(|(_, v)| v.to_owned())
                .unwrap_or_default()
        };
        (find("zoom-in"), find("zoom-out"))
    };
    let (vi_in, vi_out) = words(&vi);
    let (en_in, en_out) = words(&en);
    assert!(
        !vi_in.is_empty() && !vi_out.is_empty() && vi_in != vi_out,
        "the fieldset carries no zoom-in / zoom-out words: ({vi_in:?}, {vi_out:?})"
    );
    assert!(
        vi_in != en_in && vi_out != en_out,
        "the zoom words do not follow the page language: vi ({vi_in}, {vi_out}), en ({en_in}, {en_out})"
    );
    let map = js_method(&app_js(), "drawMap(L, holder) {");
    assert!(
        map.contains("zoomInTitle") && map.contains("zoomOutTitle"),
        "the map is drawn with Leaflet's English zoom titles"
    );
}

/// O1: on `/admin/providers`, a long account email in its badge breaks
/// inside the cell instead of running over the next one on a phone.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_14_account_email_badge_breaks_in_its_cell() {
    let (e, admin) = demo_env().await;
    provider_at_cai_lay(&e, "vuonmot", "0912000444").await;
    let html = page(&e, "/admin/providers?q=vuonmot", Some(&admin)).await;
    e.cleanup().await;
    let doc = Html::parse_document(&html);
    let email = email_of("vuonmot");
    let badge = doc
        .select(&sel(".badge"))
        .find(|b| visible_text(b) == email)
        .expect("the account email badge");
    assert!(
        badge.value().classes().any(|c| c == "text-break"),
        "the email badge does not break: {}",
        snippet(&badge)
    );
}
