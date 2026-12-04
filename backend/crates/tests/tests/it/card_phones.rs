//! No phone number on a list card (docs/work/fix-card-phone-reveal): a card's
//! "Gọi" is a link to its listing's page, which a script turns into the
//! number by asking `GET /api/explore/phone`; rendering a list counts nothing
//! against the visitor's daily phone cap, the reveal does; detail pages keep
//! the number and the Zalo button. Database tests need TEST_DATABASE_URL and
//! `--include-ignored`.

use std::net::SocketAddr;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use integration_tests::{
    body_text, categories_of, env_with_origin, install_admin, load_admin_units, place_business,
    register_provider, sign_in, Env, TEST_ORIGIN,
};

use crate::phone_cap::{
    at, businesses, cai_lay, exec, grouped, open, own_business, scalar, send_as, serve,
    shows_phone, Biz, CAI_LAY_LAT, CAI_LAY_LNG, CAP, OTHER_VISITOR, VISITOR,
};

/// The reveal endpoint (bug.md, Expected 3 and 5).
const REVEAL: &str = "/api/explore/phone";
/// The card button's word (bug.md, Expected 1).
const CALL_VI: &str = "Gọi";
const CALL_EN: &str = "Call";

/// One business of the list fixture: its number and what it lists.
struct Shop {
    id: i32,
    name: String,
    phone: String,
    service: i32,
    supply: i32,
}

/// Three verified fertiliser shops near Cai Lậy ("Đại lý Phân bón 1"…,
/// phones 0909300201…), each with one service and one supply, all matching
/// the search "phan bon".
async fn shops(e: &Env) -> Vec<Shop> {
    load_admin_units(e).await;
    let service_type = categories_of(e, "service").await[0].0;
    let supply_type = categories_of(e, "product").await[0].0;
    let mut all = Vec::new();
    for n in 1..=3 {
        let name = format!("Đại lý Phân bón {n}");
        let phone = format!("090930020{n}");
        let id: i32 = scalar(
            e,
            &format!(
                "INSERT INTO businesses (name, phone, address, is_verified)
                 VALUES ('{name}', '{phone}', 'Ấp {n}', true) RETURNING id::text AS v"
            ),
        )
        .await
        .parse()
        .unwrap();
        place_business(e, id, CAI_LAY_LAT, CAI_LAY_LNG + f64::from(n) * 0.0002).await;
        let service: i32 = scalar(
            e,
            &format!(
                "INSERT INTO services (business_id, service_type_id, name)
                 VALUES ({id}, {service_type}, 'Giao phân bón {n}') RETURNING id::text AS v"
            ),
        )
        .await
        .parse()
        .unwrap();
        let supply: i32 = scalar(
            e,
            &format!(
                "INSERT INTO products (business_id, supply_type_id, name, price)
                 VALUES ({id}, {supply_type}, 'Phân bón NPK {n}', 100000) RETURNING id::text AS v"
            ),
        )
        .await
        .parse()
        .unwrap();
        all.push(Shop {
            id,
            name,
            phone,
            service,
            supply,
        });
    }
    all
}

/// What a card of `class` links to: its listing's page.
fn card_target(class: &str, shop: &Shop) -> (&'static str, i32, String) {
    if class.contains("service-card") {
        (
            "service",
            shop.service,
            format!("/services/{}/", shop.service),
        )
    } else if class.contains("provider-card") {
        ("provider", shop.id, format!("/providers/{}/", shop.id))
    } else {
        (
            "product",
            shop.supply,
            format!("/supplies/{}/", shop.supply),
        )
    }
}

/// Checks every card of `html` showing one of `shops`: no number of any shop
/// in its markup, no `tel:`, and a `call` link to its listing's page carrying
/// the kind, the id and the reveal endpoint. Returns how many cards it checked.
fn check_cards(html: &str, shops: &[Shop], call: &str, path: &str) -> usize {
    let doc = scraper::Html::parse_document(html);
    let articles = scraper::Selector::parse("article").unwrap();
    let links = scraper::Selector::parse("a").unwrap();
    let mut checked = 0;
    for card in doc.select(&articles) {
        let text: String = card.text().collect();
        let Some(shop) = shops.iter().find(|s| text.contains(&s.name)) else {
            continue;
        };
        checked += 1;
        let inner = card.html();
        assert!(
            !inner.contains("tel:"),
            "{path}: a tel: link on a card: {inner}"
        );
        for s in shops {
            assert!(
                !shows_phone(&inner, &s.phone),
                "{path}: a number on a card: {inner}"
            );
        }
        let class = card.value().attr("class").unwrap_or_default();
        let (kind, id, target) = card_target(class, shop);
        let id = id.to_string();
        let button = card
            .select(&links)
            .find(|a| a.text().collect::<String>().contains(call))
            .unwrap_or_else(|| panic!("{path}: a {call:?} button on the card: {inner}"));
        let href = button.value().attr("href").unwrap_or_default();
        assert!(
            href.starts_with(&target) && !href.contains("lien-he"),
            "{path}: the {call:?} button links to {target}: {href}"
        );
        let values: Vec<&str> = button.value().attrs().map(|(_, v)| v).collect();
        assert!(
            values.contains(&kind),
            "{path}: the button carries its kind {kind}: {values:?}"
        );
        assert!(
            values.contains(&id.as_str()),
            "{path}: the button carries its id {id}: {values:?}"
        );
        assert!(
            values.iter().any(|v| v.contains(REVEAL)),
            "{path}: the button carries the reveal endpoint: {values:?}"
        );
    }
    checked
}

/// The list pages with cards, as `e` lists the shops.
async fn list_pages(e: &Env) -> Vec<String> {
    let (service_category, service_slug) = categories_of(e, "service").await.remove(0);
    let (supply_category, supply_slug) = categories_of(e, "product").await.remove(0);
    vec![
        "/".to_owned(),
        "/services".to_owned(),
        format!("/services/category/{service_category}/{service_slug}"),
        "/supplies".to_owned(),
        format!("/supplies/category/{supply_category}/{supply_slug}"),
        "/providers".to_owned(),
        "/search?q=phan+bon".to_owned(),
        format!("/explore?{}", cai_lay()),
    ]
}

// ── Expected 1 and 2: no number on a card; "Gọi" leads to the listing ───

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_1_list_pages_carry_no_number_and_a_call_link_to_the_listing() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    for path in list_pages(&e).await {
        let html = open(&e.router, &path, at(VISITOR), None).await;
        for s in &shops {
            assert!(
                !shows_phone(&html, &s.phone),
                "{path}: the page carries {} ({})",
                s.phone,
                s.name
            );
        }
        let checked = check_cards(&html, &shops, CALL_VI, &path);
        assert!(checked > 0, "{path} shows a card of the shops");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_2_the_search_lists_services_supplies_and_providers_without_a_number() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let html = open(&e.router, "/search?q=phan+bon", at(VISITOR), None).await;
    for kind in ["service-card", "provider-card"] {
        assert!(html.contains(kind), "the search shows a {kind}");
    }
    assert!(html.contains("Phân bón NPK 1"), "the search shows a supply");
    assert!(check_cards(&html, &shops, CALL_VI, "/search") >= 3);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_3_a_provider_page_keeps_its_number_and_its_cards_carry_none() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let s = &shops[0];
    let path = format!("/providers/{}", s.id);
    let html = open(&e.router, &path, at(VISITOR), None).await;
    assert!(
        html.contains(&format!(r#"href="tel:{}""#, s.phone)),
        "the page's own call button"
    );
    assert!(html.contains(&grouped(&s.phone)), "its label");
    let checked = check_cards(&html, &shops, CALL_VI, &path);
    assert!(checked > 0, "the page shows its supply card");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_4_the_card_button_reads_call_in_english() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    for path in ["/services", "/supplies", "/providers"] {
        let html = open(&e.router, path, at(VISITOR), Some("lang=en")).await;
        assert!(check_cards(&html, &shops, CALL_EN, path) > 0, "{path}");
    }
    e.cleanup().await;
}

// ── Expected 6: detail pages unchanged ───────────────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_5_detail_pages_keep_the_number_and_the_zalo_button() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let s = &shops[0];
    for path in [
        format!("/providers/{}", s.id),
        format!("/services/{}", s.service),
        format!("/supplies/{}", s.supply),
    ] {
        let html = open(&e.router, &path, at(VISITOR), None).await;
        assert!(
            html.contains(&format!(r#"href="tel:{}""#, s.phone)),
            "{path}: the call button"
        );
        assert!(html.contains(&grouped(&s.phone)), "{path}: its label");
        assert!(
            html.contains(&format!("zalo.me/{}", s.phone)),
            "{path}: the Zalo button"
        );
    }
    e.cleanup().await;
}

// ── Expected 4: rendering a list counts nothing against the cap ──────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_6_rendering_lists_spends_none_of_the_cap() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let bizs = businesses(&e, CAP + 100).await;
    let pages = [
        "/".to_owned(),
        "/services".to_owned(),
        "/providers".to_owned(),
        "/supplies".to_owned(),
        "/search?q=Dich+vu".to_owned(),
        format!("/explore?{}", cai_lay()),
    ];
    // The visitor scrolls the lists first.
    let mut listed: Vec<i32> = Vec::new();
    for path in &pages {
        let html = open(&e.router, path, at(VISITOR), None).await;
        for b in bizs.iter().filter(|b| html.contains(&b.name)) {
            if !listed.contains(&b.id) {
                listed.push(b.id);
            }
        }
    }
    assert!(!listed.is_empty(), "the lists show some of them");
    // Then opens the cap's worth of other businesses: every one is served.
    let others: Vec<Biz> = bizs
        .iter()
        .filter(|b| !listed.contains(&b.id))
        .take(CAP)
        .cloned()
        .collect();
    assert_eq!(others.len(), CAP, "enough businesses off the lists");
    serve(&e, &others, at(VISITOR), None).await;
    e.cleanup().await;
}

// ── Expected 3 and 5: the reveal endpoint ────────────────────────────────

fn reveal_path(kind: &str, id: i32) -> String {
    format!("{REVEAL}?kind={kind}&id={id}")
}

/// The reveal's answer as `peer` gets it: status, Cache-Control, body.
async fn reveal(
    e: &Env,
    kind: &str,
    id: i32,
    peer: SocketAddr,
    cookie: Option<&str>,
) -> (StatusCode, String, serde_json::Value) {
    let mut req = Request::get(reveal_path(kind, id));
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let res = send_as(&e.router, req.body(Body::empty()).unwrap(), peer).await;
    let status = res.status();
    let cache = res
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let text = body_text(res).await;
    let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text));
    (status, cache, body)
}

/// The number `kind`/`id` reveals to `peer`, failing on anything but a 200.
async fn revealed(
    e: &Env,
    kind: &str,
    id: i32,
    peer: SocketAddr,
    cookie: Option<&str>,
) -> serde_json::Value {
    let (status, _, body) = reveal(e, kind, id, peer, cookie).await;
    assert_eq!(status, StatusCode::OK, "{kind} {id}: {body}");
    body
}

/// What `POST /api/explore/calls` answers for `kind`/`id`: status and code.
async fn call_answer(e: &Env, kind: &str, id: i32) -> (StatusCode, serde_json::Value) {
    let req = Request::post("/api/explore/calls")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, TEST_ORIGIN)
        .body(Body::from(format!(r#"{{"kind":"{kind}","id":{id}}}"#)))
        .unwrap();
    let res = send_as(&e.router, req, at(OTHER_VISITOR)).await;
    let status = res.status();
    let text = body_text(res).await;
    let code = serde_json::from_str::<serde_json::Value>(&text)
        .map(|b| b["code"].clone())
        .unwrap_or(serde_json::Value::Null);
    (status, code)
}

async fn calls(e: &Env) -> String {
    scalar(e, "SELECT count(*)::text AS v FROM call_clicks").await
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_7_the_reveal_answers_the_number_of_each_kind_privately() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let s = &shops[0];
    for (kind, id) in [
        ("service", s.service),
        ("product", s.supply),
        ("provider", s.id),
    ] {
        let (status, cache, body) = reveal(&e, kind, id, at(VISITOR), None).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {body}");
        assert_eq!(body["phone"], s.phone.as_str(), "{kind}: {body}");
        assert_eq!(body["display"], "0909 300 201", "{kind}: {body}");
        assert!(
            cache.contains("no-store") && cache.contains("private"),
            "{kind}: Cache-Control {cache:?}"
        );
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_8_a_reveal_is_not_a_lead() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let s = &shops[0];
    assert_eq!(calls(&e).await, "0");
    for (kind, id) in [
        ("service", s.service),
        ("product", s.supply),
        ("provider", s.id),
    ] {
        let body = revealed(&e, kind, id, at(VISITOR), None).await;
        assert_eq!(body["phone"], s.phone.as_str(), "{kind}: {body}");
    }
    assert_eq!(calls(&e).await, "0", "no call recorded by a reveal");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_9_the_reveal_hides_what_a_visitor_cannot_see_as_the_call_log_does() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let (hidden_service, inactive_shop) = (&shops[0], &shops[1]);
    exec(
        &e,
        &format!(
            "UPDATE services SET is_active = false WHERE id = {}",
            hidden_service.service
        ),
    )
    .await;
    exec(
        &e,
        &format!(
            "UPDATE businesses SET is_active = false WHERE id = {}",
            inactive_shop.id
        ),
    )
    .await;
    let targets = [
        ("service", hidden_service.service),
        ("product", inactive_shop.supply),
        ("provider", inactive_shop.id),
        ("service", 999_999),
        ("product", 999_999),
        ("provider", 999_999),
    ];
    for (kind, id) in targets {
        let (call_status, call_code) = call_answer(&e, kind, id).await;
        assert_eq!(
            call_status,
            StatusCode::NOT_FOUND,
            "the call log: {kind} {id}"
        );
        let (status, _, body) = reveal(&e, kind, id, at(VISITOR), None).await;
        assert_eq!(status, call_status, "{kind} {id}: {body}");
        assert_eq!(body["code"], call_code, "{kind} {id}: {body}");
        assert!(
            !shows_phone(&body.to_string(), &hidden_service.phone)
                && !shows_phone(&body.to_string(), &inactive_shop.phone),
            "{kind} {id}: {body}"
        );
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_10_the_reveal_spends_and_keeps_to_the_cap() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    // The first business through the reveal, the cap's rest through pages.
    let first = &bizs[0];
    let body = revealed(&e, "provider", first.id, at(VISITOR), None).await;
    assert_eq!(body["phone"], first.phone.as_str(), "{body}");
    serve(&e, &bizs[1..CAP], at(VISITOR), None).await;
    // The cap is spent: a further business answers no number.
    let past = &bizs[CAP];
    let body = revealed(&e, "service", past.service, at(VISITOR), None).await;
    assert!(
        body.get("phone").is_some_and(serde_json::Value::is_null),
        "past the cap: {body}"
    );
    assert!(
        body.get("display").is_some_and(serde_json::Value::is_null),
        "past the cap: {body}"
    );
    assert!(!shows_phone(&body.to_string(), &past.phone), "{body}");
    // A business already revealed stays revealed, by any of its listings.
    let body = revealed(&e, "product", first.supply, at(VISITOR), None).await;
    assert_eq!(body["phone"], first.phone.as_str(), "{body}");
    // Another visitor has a cap of its own.
    let body = revealed(&e, "service", past.service, at(OTHER_VISITOR), None).await;
    assert_eq!(body["phone"], past.phone.as_str(), "{body}");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_an_admin_managing_providers_is_never_capped_by_the_reveal() {
    let e = env_with_origin().await;
    let admin = install_admin(&e).await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), None).await;
    let past = &bizs[CAP];
    let body = revealed(&e, "provider", past.id, at(VISITOR), None).await;
    assert!(
        body["phone"].is_null(),
        "the visitor is past the cap: {body}"
    );
    let body = revealed(&e, "provider", past.id, at(VISITOR), Some(&admin)).await;
    assert_eq!(body["phone"], past.phone.as_str(), "the admin: {body}");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_12_a_provider_is_never_capped_on_its_own_business() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let own = own_business(&e, "nongdan").await;
    place_business(&e, own, CAI_LAY_LAT, CAI_LAY_LNG).await;
    let service_type = categories_of(&e, "service").await[0].0;
    let supply_type = categories_of(&e, "product").await[0].0;
    let own_service: i32 = scalar(
        &e,
        &format!(
            "INSERT INTO services (business_id, service_type_id, name)
             VALUES ({own}, {service_type}, 'Cay xoi dat ruong') RETURNING id::text AS v"
        ),
    )
    .await
    .parse()
    .unwrap();
    let own_supply: i32 = scalar(
        &e,
        &format!(
            "INSERT INTO products (business_id, supply_type_id, name, price)
             VALUES ({own}, {supply_type}, 'Phan huu co vuon', 50000) RETURNING id::text AS v"
        ),
    )
    .await
    .parse()
    .unwrap();
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), Some(&provider)).await;
    let past = &bizs[CAP];
    let body = revealed(&e, "provider", past.id, at(VISITOR), Some(&provider)).await;
    assert!(
        body["phone"].is_null(),
        "another business, past the cap: {body}"
    );
    for (kind, id) in [
        ("provider", own),
        ("service", own_service),
        ("product", own_supply),
    ] {
        let body = revealed(&e, kind, id, at(VISITOR), Some(&provider)).await;
        assert_eq!(body["phone"], "0901234567", "its own {kind}: {body}");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_13_the_reveal_has_a_rate_limit() {
    let e = env_with_origin().await;
    let shops = shops(&e).await;
    let s = &shops[0];
    let (status, _, body) = reveal(&e, "service", s.service, at(VISITOR), None).await;
    assert_eq!(status, StatusCode::OK, "the first: {body}");
    // A budget like the call log's: well under the search's own.
    let mut limited = false;
    for _ in 0..300 {
        let (status, _, _) = reveal(&e, "service", s.service, at(VISITOR), None).await;
        if status == StatusCode::TOO_MANY_REQUESTS {
            limited = true;
            break;
        }
        assert_eq!(status, StatusCode::OK);
    }
    assert!(limited, "a visitor's reveals are rate-limited");
    e.cleanup().await;
}
