//! Harvesting the providers' phones is made costly
//! (docs/work/phone-harvesting): the JSON answers no client needs carry no
//! phone, and one visitor is served the phones of at most
//! `PHONES_PER_VISITOR_PER_DAY` distinct businesses a day, by the pages and
//! the near-me JSON list together; past that, a page offers the contact
//! request in place of the number. Database tests need TEST_DATABASE_URL and
//! `--include-ignored`.

use std::{
    collections::HashSet,
    io,
    net::{Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Request, Response, StatusCode},
    Router,
};
use integration_tests::{
    body_text, categories_of, env_with_origin, form_body, get_page, install_admin,
    load_admin_units, place_business, post_form, register_provider, sign_in, Env, TEST_ORIGIN,
};
use sea_orm::{ConnectionTrait, Statement};
use tower::ServiceExt;

/// The distinct businesses whose phones one visitor is served a day.
const CAP: usize = application::constants::PHONES_PER_VISITOR_PER_DAY as usize;

/// The visitor of these tests, another one, and one that only looks at
/// which businesses a page lists.
const VISITOR: [u8; 4] = [10, 0, 0, 1];
const OTHER_VISITOR: [u8; 4] = [10, 0, 0, 2];
const OBSERVER: [u8; 4] = [10, 0, 0, 9];

/// Cai Lậy: the bulk businesses stand east of it, the first nearest.
const CAI_LAY_LAT: f64 = 10.4150;
const CAI_LAY_LNG: f64 = 106.0850;
/// The longitude between two bulk businesses (about 22 m).
const STEP_LNG: f64 = 0.0002;

/// The note a page shows in place of the number (spec, Interface).
const NOTE_VI: &str = "Hôm nay bạn đã xem số của nhiều nhà cung cấp";
/// As Tera writes it: the apostrophe is escaped in the HTML.
const NOTE_EN: &str = "You have seen many providers&#x27; numbers today";
/// The card's button past the cap (spec, Interface).
const CONTACT_VI: &str = "Liên hệ";
const CONTACT_EN: &str = "Contact";

/// One of the bulk businesses: `n` from 1, its service and supply.
#[derive(Clone, Debug)]
struct Biz {
    n: usize,
    id: i32,
    name: String,
    phone: String,
    service: i32,
    supply: i32,
}

impl Biz {
    fn page(&self) -> String {
        format!("/providers/{}", self.id)
    }
    /// The near-me query at its own position.
    fn near(&self) -> String {
        format!(
            "lat={CAI_LAY_LAT:.4}&lng={:.4}",
            CAI_LAY_LNG + self.n as f64 * STEP_LNG
        )
    }
}

fn at(ip: [u8; 4]) -> SocketAddr {
    SocketAddr::from((ip, 40000))
}

fn at_v6(ip: &str) -> SocketAddr {
    SocketAddr::from((ip.parse::<Ipv6Addr>().unwrap(), 40000))
}

fn cai_lay() -> String {
    format!("lat={CAI_LAY_LAT:.4}&lng={CAI_LAY_LNG:.4}")
}

/// Sends one request as if from `peer` (IPv4 or IPv6).
async fn send_as(router: &Router, mut req: Request<Body>, peer: SocketAddr) -> Response<Body> {
    req.extensions_mut().insert(ConnectInfo(peer));
    router.clone().oneshot(req).await.unwrap()
}

/// A page's HTML as `peer` sees it, following the canonical-URL redirects.
async fn open(router: &Router, path: &str, peer: SocketAddr, cookie: Option<&str>) -> String {
    let mut path = path.to_owned();
    for _ in 0..3 {
        let res = send_as(router, get_page(&path, cookie), peer).await;
        let status = res.status();
        if status.is_redirection() {
            path = res.headers()[header::LOCATION].to_str().unwrap().to_owned();
            continue;
        }
        assert_eq!(status, StatusCode::OK, "{path}");
        return body_text(res).await;
    }
    panic!("{path}: too many redirects");
}

/// A JSON answer's status and text as `peer` gets it.
async fn json_text(
    router: &Router,
    path: &str,
    peer: SocketAddr,
    cookie: Option<&str>,
) -> (StatusCode, String) {
    let mut req = Request::get(path);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let res = send_as(router, req.body(Body::empty()).unwrap(), peer).await;
    let status = res.status();
    (status, body_text(res).await)
}

/// The near-me service list (`/api/explore/services` with a position).
async fn near_me(
    router: &Router,
    point: &str,
    peer: SocketAddr,
    cookie: Option<&str>,
) -> Vec<serde_json::Value> {
    let (status, text) = json_text(
        router,
        &format!("/api/explore/services?{point}"),
        peer,
        cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let body: serde_json::Value = serde_json::from_str(&text).unwrap();
    body.as_array()
        .unwrap_or_else(|| panic!("a near-me list is an array: {text}"))
        .clone()
}

/// The number as the pages group it ("0977 000 001").
fn grouped(phone: &str) -> String {
    format!("{} {} {}", &phone[..4], &phone[4..7], &phone[7..])
}

/// Whether `text` holds `phone` in any form: a `tel:` or Zalo link, the raw
/// digits or the grouped label.
fn shows_phone(text: &str, phone: &str) -> bool {
    text.contains(phone) || text.contains(&grouped(phone))
}

async fn exec(e: &Env, sql: &str) {
    e.t.db.execute_unprepared(sql).await.unwrap();
}

async fn scalar(e: &Env, sql: &str) -> String {
    e.t.db
        .query_one(Statement::from_string(
            e.t.db.get_database_backend(),
            sql.to_owned(),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "v")
        .unwrap()
}

/// `count` verified businesses "Nha cung cap 0001"… (phone 0977000001…),
/// each with one shown service "Dich vu 0001"… and one supply "Vat tu
/// 0001"…, standing a step apart east of Cai Lậy, the first nearest.
async fn businesses(e: &Env, count: usize) -> Vec<Biz> {
    let service_type = categories_of(e, "service").await[0].0;
    let supply_type = categories_of(e, "product").await[0].0;
    exec(
        e,
        &format!(
            "INSERT INTO businesses (name, phone, address, location, is_verified)
             SELECT 'Nha cung cap ' || lpad(n::text, 4, '0'), '0977' || lpad(n::text, 6, '0'),
                    'Ap ' || n,
                    ST_SetSRID(ST_MakePoint({CAI_LAY_LNG} + n * {STEP_LNG}, {CAI_LAY_LAT}), 4326)::geography,
                    true
             FROM generate_series(1, {count}) AS n"
        ),
    )
    .await;
    exec(
        e,
        &format!(
            "INSERT INTO services (business_id, service_type_id, name)
             SELECT id, {service_type}, 'Dich vu ' || right(name, 4)
             FROM businesses WHERE name LIKE 'Nha cung cap %'"
        ),
    )
    .await;
    exec(
        e,
        &format!(
            "INSERT INTO products (business_id, supply_type_id, name, price)
             SELECT id, {supply_type}, 'Vat tu ' || right(name, 4), 100000
             FROM businesses WHERE name LIKE 'Nha cung cap %'"
        ),
    )
    .await;
    let rows =
        e.t.db
            .query_all(Statement::from_string(
                e.t.db.get_database_backend(),
                "SELECT b.id, b.name, b.phone, min(s.id) AS service, min(p.id) AS supply
                 FROM businesses b JOIN services s ON s.business_id = b.id
                 JOIN products p ON p.business_id = b.id
                 WHERE b.name LIKE 'Nha cung cap %'
                 GROUP BY b.id, b.name, b.phone ORDER BY b.name"
                    .to_owned(),
            ))
            .await
            .unwrap();
    let all: Vec<Biz> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| Biz {
            n: i + 1,
            id: r.try_get("", "id").unwrap(),
            name: r.try_get("", "name").unwrap(),
            phone: r.try_get("", "phone").unwrap(),
            service: r.try_get("", "service").unwrap(),
            supply: r.try_get("", "supply").unwrap(),
        })
        .collect();
    assert_eq!(all.len(), count);
    all
}

/// Opens each business's provider page as `peer`, each showing its phone.
async fn serve(e: &Env, bizs: &[Biz], peer: SocketAddr, cookie: Option<&str>) {
    for b in bizs {
        let html = open(&e.router, &b.page(), peer, cookie).await;
        assert!(
            shows_phone(&html, &b.phone),
            "{} is served under the cap",
            b.name
        );
    }
}

/// The bulk businesses `path` lists (by name), as a fresh visitor sees it.
async fn listed(e: &Env, bizs: &[Biz], path: &str) -> Vec<Biz> {
    let html = open(&e.router, path, at(OBSERVER), None).await;
    bizs.iter()
        .filter(|b| html.contains(&b.name))
        .cloned()
        .collect()
}

/// The business id of a provider registered as `name`.
async fn own_business(e: &Env, name: &str) -> i32 {
    scalar(
        e,
        &format!("SELECT id::text AS v FROM businesses WHERE name = 'Vườn {name}'"),
    )
    .await
    .parse()
    .unwrap()
}

// ── AC-1: no phone in the JSON no client needs ───────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_1_json_lists_without_a_position_carry_no_phone() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, 3).await;
    let service_type = categories_of(&e, "service").await[0].0;
    let supply_type = categories_of(&e, "product").await[0].0;
    let sector = scalar(
        &e,
        "SELECT code AS v FROM sectors WHERE is_active ORDER BY display_order, id LIMIT 1",
    )
    .await;
    let listing = [
        "/api/explore/providers?page=1".to_owned(),
        format!("/api/explore/providers?category_id={service_type}"),
        "/api/explore/providers?sort=name_asc".to_owned(),
        "/api/explore/providers?sort=newest".to_owned(),
        "/api/explore/services".to_owned(),
        "/api/explore/services?name=Dich+vu".to_owned(),
        "/api/explore/services?sort=newest".to_owned(),
        "/api/explore/products".to_owned(),
        format!("/api/explore/products?category_id={supply_type}"),
    ];
    for path in &listing {
        let (status, text) = json_text(&e.router, path, at(VISITOR), None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(text.contains("Nha cung cap"), "{path} lists them: {text}");
        for b in &bizs {
            assert!(
                !shows_phone(&text, &b.phone),
                "{path} carries a phone: {text}"
            );
        }
    }
    for path in [
        format!("/api/explore/providers?sector={sector}"),
        format!("/api/explore/services?sector={sector}"),
    ] {
        let (status, text) = json_text(&e.router, &path, at(VISITOR), None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        for b in &bizs {
            assert!(
                !shows_phone(&text, &b.phone),
                "{path} carries a phone: {text}"
            );
        }
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_2_the_near_me_provider_list_carries_no_phone() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, 3).await;
    let path = format!("/api/explore/providers?{}", cai_lay());
    let (status, text) = json_text(&e.router, &path, at(VISITOR), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Nha cung cap"), "they are near: {text}");
    for b in &bizs {
        assert!(!shows_phone(&text, &b.phone), "{text}");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_3_json_details_carry_no_phone_for_anyone() {
    let e = env_with_origin().await;
    let b = businesses(&e, 1).await.remove(0);
    let admin = install_admin(&e).await;
    for cookie in [None, Some(admin.as_str())] {
        for path in [
            format!("/api/explore/providers/{}", b.id),
            format!("/api/explore/services/{}", b.service),
            format!("/api/explore/products/{}", b.supply),
        ] {
            let (status, text) = json_text(&e.router, &path, at(VISITOR), cookie).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert!(text.contains(&b.name), "{path}: {text}");
            assert!(
                !shows_phone(&text, &b.phone),
                "{path} (signed in: {}) carries the phone: {text}",
                cookie.is_some()
            );
        }
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_4_the_featured_data_carries_no_phone() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, 3).await;
    let sector = scalar(
        &e,
        "SELECT code AS v FROM sectors WHERE is_active ORDER BY display_order, id LIMIT 1",
    )
    .await;
    for path in [
        "/api/explore/featured".to_owned(),
        format!("/api/explore/featured?sector={sector}"),
    ] {
        let (status, text) = json_text(&e.router, &path, at(VISITOR), None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(text.contains("Nha cung cap"), "{path}: {text}");
        for b in &bizs {
            assert!(!shows_phone(&text, &b.phone), "{path}: {text}");
        }
    }
    e.cleanup().await;
}

// ── AC-2, AC-3: unchanged under the cap ──────────────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_6_the_near_me_service_list_keeps_the_phone() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let bizs = businesses(&e, 5).await;
    let items = near_me(&e.router, &cai_lay(), at(VISITOR), None).await;
    assert_eq!(items.len(), bizs.len(), "all five are near");
    for item in &items {
        let b = bizs
            .iter()
            .find(|b| i64::from(b.id) == item["business_id"].as_i64().unwrap())
            .unwrap();
        assert_eq!(item["business_phone"], b.phone.as_str(), "{item}");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_7_every_call_button_page_is_unchanged_under_the_cap() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let b = businesses(&e, 1).await.remove(0);
    let (category, slug) = categories_of(&e, "service").await.remove(0);
    let lists = [
        "/".to_owned(),
        "/services".to_owned(),
        format!("/services/category/{category}/{slug}"),
        "/providers".to_owned(),
        "/supplies".to_owned(),
        "/search?q=Dich+vu".to_owned(),
        format!("/explore?{}", cai_lay()),
    ];
    let details = [
        b.page(),
        format!("/services/{}", b.service),
        format!("/supplies/{}", b.supply),
    ];
    for path in lists.iter().chain(details.iter()) {
        let html = open(&e.router, path, at(VISITOR), None).await;
        assert!(
            html.contains(&format!(r#"href="tel:{}""#, b.phone)),
            "{path}: the call button"
        );
        assert!(html.contains(&grouped(&b.phone)), "{path}: its label");
        assert!(
            html.contains(r#"data-call-url="/api/explore/calls""#),
            "{path}: the beacon"
        );
    }
    for path in &details {
        let html = open(&e.router, path, at(VISITOR), None).await;
        assert!(
            html.contains(&format!("zalo.me/{}", b.phone)),
            "{path}: the Zalo button"
        );
    }
    e.cleanup().await;
}

// ── AC-4: the cap ────────────────────────────────────────────────────────

#[test]
fn tc_8_the_cap_is_one_hundred_businesses() {
    assert_eq!(CAP, 100, "the user's decision (spec, Rules and limits)");
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_9_the_cap_plus_one_business_is_not_served() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), None).await;
    let past = &bizs[CAP];
    let html = open(&e.router, &past.page(), at(VISITOR), None).await;
    assert!(
        !shows_phone(&html, &past.phone),
        "the cap + 1st business is not served"
    );
    let again = open(&e.router, &bizs[0].page(), at(VISITOR), None).await;
    assert!(
        shows_phone(&again, &bizs[0].phone),
        "a business served today is still served"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_10_a_business_counts_once_however_many_of_its_pages() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    let a = &bizs[0];
    let service_type = categories_of(&e, "service").await[0].0;
    let more: Vec<i32> =
        e.t.db
            .query_all(Statement::from_string(
                e.t.db.get_database_backend(),
                format!(
                    "INSERT INTO services (business_id, service_type_id, name)
                     VALUES ({id}, {service_type}, 'Dich vu A hai'),
                            ({id}, {service_type}, 'Dich vu A ba') RETURNING id",
                    id = a.id
                ),
            ))
            .await
            .unwrap()
            .iter()
            .map(|r| r.try_get("", "id").unwrap())
            .collect();
    let mut pages = vec![
        a.page(),
        format!("/services/{}", a.service),
        format!("/supplies/{}", a.supply),
    ];
    pages.extend(more.iter().map(|id| format!("/services/{id}")));
    for path in &pages {
        let html = open(&e.router, path, at(VISITOR), None).await;
        assert!(shows_phone(&html, &a.phone), "{path}");
    }
    // A was one business: the cap − 1 others are all served.
    serve(&e, &bizs[1..CAP], at(VISITOR), None).await;
    let html = open(&e.router, &bizs[CAP].page(), at(VISITOR), None).await;
    assert!(
        !shows_phone(&html, &bizs[CAP].phone),
        "then the cap is reached"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_pages_and_the_near_me_list_share_one_count() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let bizs = businesses(&e, CAP + 10).await;
    // Served first through the Mini App's list, the nearest ones.
    let items = near_me(&e.router, &cai_lay(), at(VISITOR), None).await;
    let mut served: HashSet<i32> = items
        .iter()
        .map(|i| i32::try_from(i["business_id"].as_i64().unwrap()).unwrap())
        .collect();
    assert!(!served.is_empty() && served.len() < CAP);
    // Then through pages, up to the cap.
    let rest: Vec<Biz> = bizs
        .iter()
        .filter(|b| !served.contains(&b.id))
        .take(CAP - served.len())
        .cloned()
        .collect();
    serve(&e, &rest, at(VISITOR), None).await;
    served.extend(rest.iter().map(|b| b.id));
    assert_eq!(served.len(), CAP);
    let new = bizs.iter().rev().find(|b| !served.contains(&b.id)).unwrap();
    let html = open(&e.router, &new.page(), at(VISITOR), None).await;
    assert!(!shows_phone(&html, &new.phone), "past the cap on a page");
    let items = near_me(&e.router, &new.near(), at(VISITOR), None).await;
    assert!(
        items.iter().any(|i| i["business_id"] == new.id),
        "the new business is in the list near it"
    );
    for item in &items {
        let id = i32::try_from(item["business_id"].as_i64().unwrap()).unwrap();
        if served.contains(&id) {
            assert!(item["business_phone"].is_string(), "served: {item}");
        } else {
            assert!(item["business_phone"].is_null(), "not served: {item}");
        }
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_12_a_list_page_crossing_the_cap_shows_the_slots_left() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 25).await;
    let on_page = listed(&e, &bizs, "/providers").await;
    assert!(
        on_page.len() >= 10,
        "a page of at least ten: {}",
        on_page.len()
    );
    let off_page: Vec<Biz> = bizs
        .iter()
        .filter(|b| !on_page.iter().any(|p| p.id == b.id))
        .take(CAP - 5)
        .cloned()
        .collect();
    assert_eq!(off_page.len(), CAP - 5);
    serve(&e, &off_page, at(VISITOR), None).await;
    let html = open(&e.router, "/providers", at(VISITOR), None).await;
    for b in &on_page {
        assert!(html.contains(&b.name), "the same page: {}", b.name);
    }
    let shown = on_page
        .iter()
        .filter(|b| shows_phone(&html, &b.phone))
        .count();
    assert_eq!(shown, 5, "the five slots left, no more, no fewer");
    e.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_13_parallel_pages_cannot_pass_the_cap() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 20).await;
    let mut all = tokio::task::JoinSet::new();
    for b in bizs {
        let router = e.router.clone();
        all.spawn(async move {
            let html = open(&router, &b.page(), at(VISITOR), None).await;
            shows_phone(&html, &b.phone)
        });
    }
    let mut served = 0;
    while let Some(shown) = all.join_next().await {
        served += usize::from(shown.unwrap());
    }
    assert_eq!(served, CAP);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_14_one_ipv6_64_is_one_visitor() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at_v6("2001:db8:1:1::1"), None).await;
    let past = &bizs[CAP];
    let html = open(&e.router, &past.page(), at_v6("2001:db8:1:1::2"), None).await;
    assert!(
        !shows_phone(&html, &past.phone),
        "another address of the same /64 is the same visitor"
    );
    let html = open(&e.router, &past.page(), at_v6("2001:db8:1:2::1"), None).await;
    assert!(
        shows_phone(&html, &past.phone),
        "another /64 is another visitor"
    );
    e.cleanup().await;
}

// ── AC-11: an IPv6 /48 is capped too ─────────────────────────────────────

/// The distinct businesses one IPv6 /48 is served a day, across its /64s.
const BLOCK_CAP: usize = application::constants::PHONES_PER_BLOCK_PER_DAY as usize;

/// The `k`th /64 of the test's /48 (`2001:db8:5::/48`).
fn in_block(k: usize) -> SocketAddr {
    at_v6(&format!("2001:db8:5:{k:x}::1"))
}

/// Serves the first `BLOCK_CAP` businesses to the /48, each of its /64s
/// up to its own cap; returns the next /64, served nothing yet.
async fn fill_the_block(e: &Env, bizs: &[Biz]) -> SocketAddr {
    let mut k = 1;
    for chunk in bizs[..BLOCK_CAP].chunks(CAP) {
        serve(e, chunk, in_block(k), None).await;
        k += 1;
    }
    in_block(k)
}

#[test]
fn tc_35_the_block_cap_is_five_visitor_caps() {
    assert_eq!(BLOCK_CAP, 500, "the user's decision (spec, AC-11)");
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_36_a_full_block_serves_no_further_business_to_any_of_its_64s() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, BLOCK_CAP + 1).await;
    let fresh = fill_the_block(&e, &bizs).await;
    let next = &bizs[BLOCK_CAP];
    let html = open(&e.router, &next.page(), fresh, None).await;
    assert!(
        !shows_phone(&html, &next.phone),
        "a /64 under its own cap gets no further business once its /48 is full"
    );
    assert!(
        html.contains(r#"id="lien-he""#),
        "the contact sheet instead"
    );
    let known = &bizs[0];
    let html = open(&e.router, &known.page(), fresh, None).await;
    assert!(
        shows_phone(&html, &known.phone),
        "a business the /48 was already served is not a further one"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_37_another_48_and_an_ipv4_visitor_are_not_held_by_a_full_block() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, BLOCK_CAP + 1).await;
    fill_the_block(&e, &bizs).await;
    let next = &bizs[BLOCK_CAP];
    let html = open(&e.router, &next.page(), at_v6("2001:db8:6:1::1"), None).await;
    assert!(shows_phone(&html, &next.phone), "another /48");
    let html = open(&e.router, &next.page(), at(VISITOR), None).await;
    assert!(shows_phone(&html, &next.phone), "an IPv4 visitor");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_38_a_capped_64_uses_none_of_its_blocks_slots() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, BLOCK_CAP + CAP).await;
    // The first /64 is served its cap, then refused as many more.
    serve(&e, &bizs[..CAP], in_block(1), None).await;
    for b in &bizs[CAP..2 * CAP] {
        let html = open(&e.router, &b.page(), in_block(1), None).await;
        assert!(!shows_phone(&html, &b.phone), "past its own cap");
    }
    // Those refusals took none of the /48's slots: four more /64s are
    // served the rest of the block's cap, every one of them.
    for (k, chunk) in (2..).zip(bizs[2 * CAP..BLOCK_CAP + CAP].chunks(CAP)) {
        serve(&e, chunk, in_block(k), None).await;
    }
    e.cleanup().await;
}

// ── AC-5: past the cap, the contact request ──────────────────────────────

/// A visitor served the first `CAP` businesses of `bizs`.
async fn past_the_cap(e: &Env, bizs: &[Biz]) {
    serve(e, &bizs[..CAP], at(VISITOR), None).await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_16_past_the_cap_a_provider_page_offers_the_contact_request() {
    let e = env_with_origin().await;
    let admin = install_admin(&e).await;
    let res = send_as(
        &e.router,
        post_form(
            "/admin/settings",
            &[
                ("group", "support"),
                ("support.phone", "0281234567"),
                ("support.zalo_url", ""),
                ("support.email", ""),
            ],
            Some(&admin),
        ),
        at([127, 0, 0, 1]),
    )
    .await;
    assert_eq!(
        res.status(),
        StatusCode::SEE_OTHER,
        "the support line saved"
    );
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let b = &bizs[CAP];
    let html = open(&e.router, &b.page(), at(VISITOR), None).await;
    assert!(!html.contains(&format!("tel:{}", b.phone)));
    assert!(!html.contains(&format!("zalo.me/{}", b.phone)));
    assert!(!shows_phone(&html, &b.phone), "no number in any form");
    assert!(html.contains(NOTE_VI), "the note");
    assert!(html.contains(r#"id="lien-he""#), "the contact sheet");
    assert!(html.contains(r#"action="/contact""#));
    assert!(html.contains(&format!(r#"name="business_id" value="{}""#, b.id)));
    assert!(
        html.contains(r#"href="tel:0281234567""#),
        "the platform's own line is not capped"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_17_past_the_cap_service_and_supply_pages_offer_the_contact_request() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let b = &bizs[CAP];
    let service = open(
        &e.router,
        &format!("/services/{}", b.service),
        at(VISITOR),
        None,
    )
    .await;
    let supply = open(
        &e.router,
        &format!("/supplies/{}", b.supply),
        at(VISITOR),
        None,
    )
    .await;
    for (what, html) in [("service", &service), ("supply", &supply)] {
        assert!(!shows_phone(html, &b.phone), "{what}: no number");
        assert!(html.contains(NOTE_VI), "{what}: the note");
        assert!(html.contains(r#"id="lien-he""#), "{what}: the sheet");
        assert!(html.contains(r#"action="/contact""#), "{what}");
    }
    assert!(
        service.contains(&format!(r#"<option value="{}" selected>"#, b.service)),
        "the sheet asks about this service"
    );
    assert!(
        supply.contains(&format!(r#"name="product_id" value="{}""#, b.supply)),
        "the sheet asks about this supply"
    );
    e.cleanup().await;
}

/// Checks every bulk card of `html`: a business in `served` keeps its call
/// button; any other has no number and a `label` link to its listing's page.
/// Returns how many unserved cards were checked.
fn check_cards(html: &str, bizs: &[Biz], served: &HashSet<i32>, label: &str, path: &str) -> usize {
    let doc = scraper::Html::parse_document(html);
    let articles = scraper::Selector::parse("article").unwrap();
    let links = scraper::Selector::parse("a").unwrap();
    let mut unserved = 0;
    for card in doc.select(&articles) {
        let text: String = card.text().collect();
        let Some(b) = bizs.iter().find(|b| text.contains(&b.name)) else {
            continue;
        };
        let inner = card.html();
        let class = card.value().attr("class").unwrap_or_default();
        let target = if class.contains("service-card") {
            format!("/services/{}/", b.service)
        } else if class.contains("provider-card") {
            format!("/providers/{}/", b.id)
        } else {
            format!("/supplies/{}/", b.supply)
        };
        if served.contains(&b.id) {
            assert!(
                inner.contains(&format!("tel:{}", b.phone)),
                "{path}: a served card keeps its call button: {inner}"
            );
            continue;
        }
        unserved += 1;
        assert!(!inner.contains("tel:"), "{path}: no call button: {inner}");
        assert!(!shows_phone(&inner, &b.phone), "{path}: no number: {inner}");
        assert!(
            card.select(&links).any(|a| {
                a.value()
                    .attr("href")
                    .is_some_and(|h| h.starts_with(&target))
                    && a.text().collect::<String>().contains(label)
            }),
            "{path}: a {label:?} link to {target}: {inner}"
        );
    }
    unserved
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_18_past_the_cap_a_card_leads_to_the_listing_page() {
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
    let mut on_pages: Vec<Biz> = Vec::new();
    for path in &pages {
        for b in listed(&e, &bizs, path).await {
            if !on_pages.iter().any(|o| o.id == b.id) {
                on_pages.push(b);
            }
        }
    }
    // One business of the pages is served; the rest of the cap elsewhere.
    let first = on_pages[0].clone();
    let elsewhere: Vec<Biz> = bizs
        .iter()
        .filter(|b| !on_pages.iter().any(|o| o.id == b.id))
        .take(CAP - 1)
        .cloned()
        .collect();
    assert_eq!(elsewhere.len(), CAP - 1, "enough businesses off the pages");
    serve(&e, std::slice::from_ref(&first), at(VISITOR), None).await;
    serve(&e, &elsewhere, at(VISITOR), None).await;
    let served: HashSet<i32> = elsewhere.iter().map(|b| b.id).chain([first.id]).collect();
    for path in &pages {
        let html = open(&e.router, path, at(VISITOR), None).await;
        let unserved = check_cards(&html, &bizs, &served, CONTACT_VI, path);
        assert!(unserved > 0, "{path} shows a business not served");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_19_the_capped_texts_in_english() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 25).await;
    let on_page = listed(&e, &bizs, "/services").await;
    let elsewhere: Vec<Biz> = bizs
        .iter()
        .filter(|b| !on_page.iter().any(|o| o.id == b.id))
        .take(CAP)
        .cloned()
        .collect();
    assert_eq!(elsewhere.len(), CAP);
    serve(&e, &elsewhere, at(VISITOR), Some("lang=en")).await;
    let served: HashSet<i32> = elsewhere.iter().map(|b| b.id).collect();
    let html = open(&e.router, "/services", at(VISITOR), Some("lang=en")).await;
    assert!(check_cards(&html, &bizs, &served, CONTACT_EN, "/services (en)") > 0);
    let page = open(&e.router, &on_page[0].page(), at(VISITOR), Some("lang=en")).await;
    assert!(page.contains(NOTE_EN), "the note in English");
    assert!(!page.contains(NOTE_VI));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_20_past_the_cap_the_contact_request_goes_through() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let b = &bizs[CAP];
    let html = open(&e.router, &b.page(), at(VISITOR), None).await;
    assert!(!shows_phone(&html, &b.phone));
    assert!(html.contains(r#"action="/contact""#));
    let (id, service) = (b.id.to_string(), b.service.to_string());
    let req = Request::post("/contact")
        .header(header::ACCEPT, "text/html")
        .header(header::ORIGIN, TEST_ORIGIN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form_body(&[
            ("business_id", &id),
            ("requester_phone", "0912345678"),
            ("service_id", &service),
            ("requester_name", "Nguyễn Văn A"),
            ("note", "Ao 500 m2"),
        ])))
        .unwrap();
    let res = send_as(&e.router, req, at(VISITOR)).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let location = res.headers()[header::LOCATION].to_str().unwrap();
    assert!(
        location.starts_with(&format!("/providers/{}/", b.id)),
        "{location}"
    );
    let flash = res.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(flash.starts_with("flash=contact_sent;"), "{flash}");
    assert_eq!(
        scalar(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM inquiries WHERE business_id = {}",
                b.id
            )
        )
        .await,
        "1",
        "the request is stored: a lead"
    );
    e.cleanup().await;
}

// ── AC-6: past the cap, the near-me JSON ─────────────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_21_past_the_cap_the_near_me_list_leaves_the_phone_out() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let bizs = businesses(&e, CAP + 10).await;
    // The ten nearest are left out; the rest are the cap.
    serve(&e, &bizs[10..], at(VISITOR), None).await;
    let served: HashSet<i32> = bizs[10..].iter().map(|b| b.id).collect();
    let items = near_me(&e.router, &cai_lay(), at(VISITOR), None).await;
    assert!(items.len() > 10, "served and unserved both listed");
    let mut unserved = 0;
    for item in &items {
        let id = i32::try_from(item["business_id"].as_i64().unwrap()).unwrap();
        let b = bizs.iter().find(|b| b.id == id).unwrap();
        if served.contains(&id) {
            assert_eq!(item["business_phone"], b.phone.as_str(), "{item}");
        } else {
            unserved += 1;
            assert!(
                item.get("business_phone").is_some_and(|p| p.is_null()),
                "the field is there, null: {item}"
            );
            assert!(!shows_phone(&item.to_string(), &b.phone), "{item}");
        }
    }
    assert_eq!(unserved, 10);
    e.cleanup().await;
}

// ── AC-7: counted apart; who is exempt ───────────────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_23_another_visitor_is_counted_apart() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let b = &bizs[CAP];
    let item_of = |items: &[serde_json::Value]| {
        items
            .iter()
            .find(|i| i["business_id"] == b.id)
            .cloned()
            .unwrap()
    };
    assert!(
        item_of(&near_me(&e.router, &b.near(), at(VISITOR), None).await)["business_phone"]
            .is_null()
    );
    let html = open(&e.router, &b.page(), at(OTHER_VISITOR), None).await;
    assert!(
        shows_phone(&html, &b.phone),
        "the other visitor sees the number"
    );
    let item = item_of(&near_me(&e.router, &b.near(), at(OTHER_VISITOR), None).await);
    assert_eq!(item["business_phone"], b.phone.as_str());
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_24_an_admin_managing_providers_is_never_capped() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let admin = install_admin(&e).await;
    let bizs = businesses(&e, CAP + 5).await;
    serve(&e, &bizs, at(VISITOR), Some(&admin)).await;
    for item in near_me(&e.router, &bizs[CAP].near(), at(VISITOR), Some(&admin)).await {
        assert!(item["business_phone"].is_string(), "{item}");
    }
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_25_an_admin_without_provider_manage_is_capped() {
    let e = env_with_origin().await;
    let admin = install_admin(&e).await;
    exec(
        &e,
        "DELETE FROM role_permissions WHERE permission_id =
           (SELECT id FROM permissions WHERE code = 'provider.manage')",
    )
    .await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), Some(&admin)).await;
    let html = open(&e.router, &bizs[CAP].page(), at(VISITOR), Some(&admin)).await;
    assert!(!shows_phone(&html, &bizs[CAP].phone));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_26_a_provider_on_other_listings_is_capped() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), Some(&provider)).await;
    let html = open(&e.router, &bizs[CAP].page(), at(VISITOR), Some(&provider)).await;
    assert!(!shows_phone(&html, &bizs[CAP].phone));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_27_a_provider_on_its_own_listings_is_never_capped() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let own = own_business(&e, "nongdan").await;
    place_business(&e, own, CAI_LAY_LAT, CAI_LAY_LNG).await;
    let service_type = categories_of(&e, "service").await[0].0;
    let supply_type = categories_of(&e, "product").await[0].0;
    let own_service = scalar(
        &e,
        &format!(
            "INSERT INTO services (business_id, service_type_id, name)
             VALUES ({own}, {service_type}, 'Cay xoi dat ruong') RETURNING id::text AS v"
        ),
    )
    .await;
    let own_supply = scalar(
        &e,
        &format!(
            "INSERT INTO products (business_id, supply_type_id, name, price)
             VALUES ({own}, {supply_type}, 'Phan huu co vuon', 50000) RETURNING id::text AS v"
        ),
    )
    .await;
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let bizs = businesses(&e, CAP + 1).await;
    serve(&e, &bizs[..CAP], at(VISITOR), Some(&provider)).await;
    let control = open(&e.router, &bizs[CAP].page(), at(VISITOR), Some(&provider)).await;
    assert!(!shows_phone(&control, &bizs[CAP].phone), "past the cap");
    for path in [
        format!("/providers/{own}"),
        format!("/services/{own_service}"),
        format!("/supplies/{own_supply}"),
        "/search?q=Cay+xoi+dat+ruong".to_owned(),
    ] {
        let html = open(&e.router, &path, at(VISITOR), Some(&provider)).await;
        assert!(
            html.contains(r#"href="tel:0901234567""#),
            "{path}: its own number"
        );
    }
    e.cleanup().await;
}

// ── AC-8: the log line ───────────────────────────────────────────────────

/// What the app logs while a test runs, kept in memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn warnings(&self) -> Vec<String> {
        String::from_utf8_lossy(&self.0.lock().unwrap())
            .lines()
            .filter(|l| l.contains("WARN"))
            .map(str::to_owned)
            .collect()
    }
}

/// A second subscriber (enabling nothing) kept registered on a thread of its
/// own while a capture runs. With a single registered subscriber,
/// tracing-core asks the subscriber of whichever thread first reaches a log
/// line whether it is wanted, and remembers the answer for every thread: a
/// test running beside this one, with no subscriber, would turn the warning
/// off for the capture too. With two, it asks both, so the line stays on.
struct SecondDispatcher {
    stop: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SecondDispatcher {
    fn start() -> Self {
        use tracing_subscriber::util::SubscriberInitExt;
        let (ready, is_ready) = std::sync::mpsc::channel();
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            let _guard = tracing_subscriber::fmt()
                .with_writer(io::sink)
                .with_max_level(tracing_subscriber::filter::LevelFilter::OFF)
                .finish()
                .set_default();
            ready.send(()).unwrap();
            let _ = stopped.recv();
        });
        is_ready.recv().unwrap();
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for SecondDispatcher {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_28_reaching_the_cap_logs_one_warning_without_who() {
    use tracing_subscriber::util::SubscriberInitExt;

    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 11).await;
    let logs = Captured::default();
    let writer = logs.clone();
    let _capture = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .without_time()
        .with_env_filter(tracing_subscriber::EnvFilter::new(
            "warn,sqlx=off,sea_orm=off",
        ))
        .finish()
        .set_default();
    let _second = SecondDispatcher::start();

    serve(&e, &bizs[..CAP], at(VISITOR), None).await;
    assert_eq!(logs.warnings(), Vec::<String>::new(), "none while served");
    // The first refusal is logged; the next ones are not.
    for b in &bizs[CAP..] {
        let html = open(&e.router, &b.page(), at(VISITOR), None).await;
        assert!(!shows_phone(&html, &b.phone));
    }
    let after_first = logs.warnings();
    assert_eq!(
        after_first.len(),
        1,
        "one warning for the visitor: {after_first:?}"
    );
    let count = regex::Regex::new(r"\b(\d+)\b").unwrap();
    let numbers = |line: &str| -> Vec<String> {
        count.captures_iter(line).map(|c| c[1].to_owned()).collect()
    };
    assert!(
        numbers(&after_first[0]).contains(&"1".to_owned()),
        "one visitor capped today: {}",
        after_first[0]
    );
    // Another visitor reaching it: a second line, counting two.
    serve(&e, &bizs[..CAP], at(OTHER_VISITOR), None).await;
    open(&e.router, &bizs[CAP].page(), at(OTHER_VISITOR), None).await;
    let all = logs.warnings();
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        numbers(&all[1]).contains(&"2".to_owned()),
        "two visitors capped today: {}",
        all[1]
    );
    let hash = regex::Regex::new(r"[0-9a-fA-F]{64}").unwrap();
    for line in &all {
        assert!(!line.contains("10.0.0."), "no address: {line}");
        assert!(!hash.is_match(line), "no hash: {line}");
    }
    e.cleanup().await;
}

// ── AC-9: leads and the farmer's forms ───────────────────────────────────

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_29_past_the_cap_a_tap_on_a_served_number_is_a_lead() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let html = open(&e.router, &bizs[CAP].page(), at(VISITOR), None).await;
    assert!(!shows_phone(&html, &bizs[CAP].phone), "past the cap");
    let b = &bizs[0];
    let tap = Request::post("/api/explore/calls")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, TEST_ORIGIN)
        .body(Body::from(format!(
            r#"{{"kind":"service","id":{}}}"#,
            b.service
        )))
        .unwrap();
    let res = send_as(&e.router, tap, at(VISITOR)).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        scalar(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM call_clicks WHERE business_id = {}",
                b.id
            )
        )
        .await,
        "1"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_30_past_the_cap_the_review_and_hire_request_forms_go_through() {
    let e = env_with_origin().await;
    let bizs = businesses(&e, CAP + 1).await;
    past_the_cap(&e, &bizs).await;
    let b = &bizs[CAP];
    let html = open(&e.router, &b.page(), at(VISITOR), None).await;
    assert!(!shows_phone(&html, &b.phone), "past the cap");

    // A review from the phone of a request the provider answered.
    let inquiry = e
        .state
        .usecases
        .explore
        .contact_request(application::inputs::ContactInput {
            business_id: b.id,
            topic: "Phun thuốc 2 ha".into(),
            requester_name: "Chú Tư".into(),
            requester_phone: "0912345678".into(),
            note: None,
            service_id: None,
            product_id: None,
            client: String::new(),
        })
        .await
        .unwrap()
        .id;
    exec(
        &e,
        &format!(
            "UPDATE inquiries SET status = 'contacted', answered_on = now() WHERE id = {inquiry}"
        ),
    )
    .await;
    let id = b.id.to_string();
    let review = post_form(
        "/reviews",
        &[
            ("business_id", &id),
            ("reviewer_name", "Chú Tư"),
            ("reviewer_phone", "0912345678"),
            ("rating", "5"),
            ("comment", "Phun kỹ, đúng hẹn"),
        ],
        None,
    );
    let res = send_as(&e.router, review, at(VISITOR)).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        scalar(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM reviews WHERE business_id = {} AND NOT is_visible",
                b.id
            )
        )
        .await,
        "1",
        "the review is stored, hidden"
    );

    // Hire requests, from the page and from the Mini App's JSON.
    let category = categories_of(&e, "service").await[0].0.to_string();
    let area = scalar(&e, "SELECT min(id)::text AS v FROM locations").await;
    let job = post_form(
        "/jobs",
        &[
            ("category_id", &category),
            ("location_id", &area),
            ("description", "Phun thuoc 3 cong lua"),
            ("requester_name", "Chu Ba"),
            ("requester_phone", "0912345678"),
        ],
        None,
    );
    let res = send_as(&e.router, job, at(VISITOR)).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let api = Request::post("/api/explore/jobs")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, TEST_ORIGIN)
        .body(Body::from(format!(
            r#"{{"category_id":{category},"location_id":{area},"description":"Muc bun ao",
                "requester_name":"Chu Ba","requester_phone":"0912345679"}}"#
        )))
        .unwrap();
    let res = send_as(&e.router, api, at(VISITOR)).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    assert_eq!(
        scalar(&e, "SELECT count(*)::text AS v FROM job_posts").await,
        "2"
    );
    e.cleanup().await;
}
