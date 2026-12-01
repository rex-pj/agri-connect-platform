//! /admin/demand: leads by category × area × week, small figures hidden,
//! demo data and spam left out, the CSV and JSON of the same figures.
//! Database tests need TEST_DATABASE_URL and `--include-ignored`.

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use integration_tests::{
    body_text, categories_of, env_with_origin, get_page, install_admin, json_body,
    load_admin_units, place_business, register_provider, send, send_from, sign_in, Env,
    TEST_ORIGIN,
};
use sea_orm::{ConnectionTrait, Statement};

/// Wednesday 10:00 of last week, Vietnam time: inside the report's last week.
pub(crate) const LAST_WEEK: &str = "((date_trunc('week', now() AT TIME ZONE 'Asia/Ho_Chi_Minh') \
     - interval '5 days' + interval '10 hours') AT TIME ZONE 'Asia/Ho_Chi_Minh')";

/// The commune the shops of these tests lie in (by Cai Lậy, Đồng Tháp), and
/// what the report calls it.
const BINH_PHU: &str = "28471";
const BINH_PHU_LABEL: &str = "Xã Bình Phú, Đồng Tháp";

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

async fn exec(e: &Env, sql: &str) {
    e.t.db.execute_unprepared(sql).await.unwrap();
}

/// The provider `who`'s business, placed by Cai Lậy, with one service
/// in the first service category; returns (business id, service id, its
/// category name).
pub(crate) async fn provider_at_cai_lay(e: &Env, who: &str, phone: &str) -> (i32, i32, String) {
    let token = register_provider(&e.state, who, phone).await;
    let (category, _) = categories_of(e, "service").await.remove(0);
    let name = scalar(
        e,
        &format!("SELECT name AS v FROM service_types WHERE id = {category}"),
    )
    .await;
    let req = Request::post("/api/provider/services")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, TEST_ORIGIN)
        .body(Body::from(format!(r#"{{"category_id":{category}}}"#)))
        .unwrap();
    let service = json_body(send(&e.router, req).await).await["id"]
        .as_i64()
        .unwrap() as i32;
    let business: i32 = scalar(
        e,
        &format!("SELECT id::text AS v FROM businesses WHERE name = 'Vườn {who}'"),
    )
    .await
    .parse()
    .unwrap();
    place_business(e, business, 10.415, 106.085).await;
    (business, service, name)
}

async fn taps(e: &Env, business: i32, service: i32, channel: &str, n: usize) {
    for _ in 0..n {
        exec(
            e,
            &format!(
                "INSERT INTO call_clicks (business_id, service_id, channel, created_on) \
                 VALUES ({business}, {service}, '{channel}', {LAST_WEEK})"
            ),
        )
        .await;
    }
}

async fn inquiry(e: &Env, business: i32, service: i32, phone: &str, status: &str) {
    exec(
        e,
        &format!(
            "INSERT INTO inquiries (business_id, service_id, topic, requester_name, \
             requester_phone, status, created_on) \
             VALUES ({business}, {service}, 't', 'n', '{phone}', '{status}', {LAST_WEEK})"
        ),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn the_report_counts_real_leads_by_area_and_hides_small_figures() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let admin = install_admin(&e).await;
    let (business, service, category) = provider_at_cai_lay(&e, "nongdan", "0901234567").await;
    // 6 calls, 2 Zalo, 2 requests from one phone, 1 spam: 10 leads.
    taps(&e, business, service, "call", 6).await;
    taps(&e, business, service, "zalo", 2).await;
    inquiry(&e, business, service, "0912345678", "new").await;
    inquiry(&e, business, service, "0912345678", "contacted").await;
    inquiry(&e, business, service, "0999999999", "spam").await;

    let res = send(&e.router, get_page("/admin/demand", Some(&admin))).await;
    assert_eq!(res.status(), StatusCode::OK);
    let page = body_text(res).await;
    assert!(page.contains(&category));
    assert!(page.contains("Xã Bình Phú"), "the commune of the shop");
    assert!(
        page.contains(r#"<optgroup label="Đồng Tháp">"#)
            && page.contains(r#"<option value="p82" data-name="Cả tỉnh Đồng Tháp""#),
        "its province, a group led by the whole province"
    );
    assert!(page.contains("&lt; 5"), "2 Zalo taps are hidden");

    // JSON: the same figures, a hidden one is null.
    let token = e
        .state
        .usecases
        .auth
        .login(
            "quantri@example.vn".into(),
            "matkhau123".into(),
            integration_tests::CLIENT,
        )
        .await
        .unwrap()
        .token;
    let req = Request::get("/api/admin/reports/demand")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let json = json_body(send(&e.router, req).await).await;
    let row = &json["rows"][0];
    assert_eq!(row["calls"]["value"], 6);
    assert_eq!(row["zalo"]["value"], serde_json::Value::Null);
    assert_eq!(
        row["inquiries"]["value"],
        serde_json::Value::Null,
        "2 requests: hidden"
    );
    assert_eq!(row["weeks"][7]["value"], 10, "no spam");
    assert_eq!(json["with_demo"], false, "no demo data loaded");
    assert_eq!(
        row["total"]["value"], 10,
        "two hidden parts give neither away"
    );
    let cai_lay = json["areas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["label"] == BINH_PHU_LABEL)
        .unwrap()
        .clone();
    assert_eq!(cai_lay["value"], format!("w{BINH_PHU}"));
    assert_eq!(cai_lay["total"]["value"], 10);
    assert_eq!(cai_lay["weeks"][7]["value"], 10, "its leads by week");
    assert_eq!(cai_lay["weeks"][0]["value"], 0);
    assert_eq!(cai_lay["weeks_at_bar"], 0);
    assert_eq!(cai_lay["steady"], false);
    // The page shows how near it is to steady: its average a week against
    // the goal (10 leads over 8 weeks: 1), its weeks as squares, each named
    // by its week and figure, none reached; each area leads to its report.
    assert!(page.contains("admin-table admin-table--matrix area-progress"));
    assert!(page.contains("1/tuần"));
    assert!(page.contains(r#": 10"></span>"#));
    assert!(!page.contains("area-progress__week--met"));
    assert!(page.contains("0/8 tuần"));
    // Every area: the province's row, its wards only once it is in focus.
    assert!(page.contains(r#"href="/admin/demand?area=p82""#));
    assert!(!page.contains(&format!(r#"href="/admin/demand?area=w{BINH_PHU}""#)));
    // The category × week table is shaded: the one week with leads is the
    // darkest, the legend under it.
    assert!(page.contains("demand-heat demand-heat--4"));
    assert!(
        !page.contains("demand-heat demand-heat--0"),
        "a zero is not shaded"
    );
    assert!(page.contains("Màu càng đậm, tuần đó càng nhiều liên hệ."));
    assert_eq!(json["areas"][0]["value"], "p82", "the province first");
    assert_eq!(json["areas"][0]["total"]["value"], 10);

    // Narrowed to the province: its commune's leads; to another: no rows.
    let page =
        body_text(send(&e.router, get_page("/admin/demand?area=p82", Some(&admin))).await).await;
    assert!(page.contains(&category));
    let page =
        body_text(send(&e.router, get_page("/admin/demand?area=p91", Some(&admin))).await).await;
    assert!(page.contains("Chưa có liên hệ nào trong các tuần này."));

    // CSV: a header line, the category, the hidden figure as "< 5".
    let res = send(&e.router, get_page("/admin/demand.csv", Some(&admin))).await;
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "text/csv; charset=utf-8"
    );
    let csv = body_text(res).await;
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.contains(&category));
    assert!(csv.contains("< 5"));

    let dashboard =
        body_text(send(&e.router, get_page("/admin/dashboard", Some(&admin))).await).await;
    assert!(dashboard.contains("Khu vực đều đặn"));
    assert!(dashboard.contains("8 tuần liền, mỗi tuần từ 20 liên hệ"));
    assert!(dashboard.contains(r#"href="/admin/demand""#));
    assert!(dashboard.contains("Khu vực gần đều đặn"));
    assert!(
        dashboard.contains(&format!(r#"href="/admin/demand?area=w{BINH_PHU}""#)),
        "each area leads to its own report"
    );
    assert!(dashboard.contains("admin-table admin-table--matrix area-progress"));
    // As on the report: the province a top row, its commune under it by its
    // own name, the last of its group, never the full "ward, province".
    let top = dashboard
        .find(r#"class="area-progress__top""#)
        .expect("the province");
    let ward = dashboard
        .find(r#"class="area-progress__ward area-progress__ward--last""#)
        .expect("its commune");
    assert!(top < ward, "the commune follows its province");
    assert!(!dashboard.contains(BINH_PHU_LABEL));
    // The cards say how they moved: one provider listed this week, 8 taps
    // against none in the 30 days before.
    // The figure (an arrow and the sign) apart from its words.
    assert!(dashboard.contains("stat-card__delta--up"));
    assert!(dashboard.contains("</i> +1</span>") && dashboard.contains("mới trong 7 ngày"));
    assert!(dashboard.contains("</i> +8</span>") && dashboard.contains("so với 30 ngày trước"));
    // The weekly leads as columns, each labelled with its figure.
    assert!(dashboard.contains(r#"<svg class="week-columns""#));
    assert!(dashboard.contains(r#"week-columns__bar--leads"#));
    assert!(dashboard.contains(r#"text-anchor="middle">10</text>"#));
    assert!(
        dashboard.contains("Xem bảng số liệu"),
        "the table folded under"
    );

    // A provider cannot read it.
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let res = send(&e.router, get_page("/admin/demand", Some(&provider))).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    e.cleanup().await;
}

/// Waits for the background search records to land.
async fn searches_stored(e: &Env, n: i64) {
    for _ in 0..100 {
        let stored: i64 = scalar(e, "SELECT count(*)::text AS v FROM search_events")
            .await
            .parse()
            .unwrap();
        if stored >= n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("searches were not recorded");
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn searches_are_recorded_without_who_and_unmet_ones_are_listed() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let admin = install_admin(&e).await;
    // Five farmers search the same words; the first one reloads the page,
    // which is the same search.
    for n in 0..5_u8 {
        let res = send_from(
            &e.router,
            get_page("/search?q=+May+Xoi+Lua+", None),
            [10, 0, 0, n],
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
    }
    send_from(
        &e.router,
        get_page("/search?q=may+xoi+lua", None),
        [10, 0, 0, 0],
    )
    .await;
    // A tab switch is the same search, and so is narrowing it to a sector; a
    // page without words is none.
    send(
        &e.router,
        get_page("/search?q=may+xoi+lua&tab=products", None),
    )
    .await;
    send(
        &e.router,
        get_page("/search?q=may+xoi+lua&sector=crop", None),
    )
    .await;
    send(&e.router, get_page("/search?q=", None)).await;
    let cai_lay = scalar(
        &e,
        "SELECT id::text AS v FROM locations WHERE label = 'Cai Lậy, Đồng Tháp'",
    )
    .await;
    send(
        &e.router,
        get_page(&format!("/explore?location_id={cai_lay}"), None),
    )
    .await;
    // The same visitor near the same place by its device position: the
    // same search, wherever made.
    send(
        &e.router,
        get_page("/explore?lat=10.4150&lng=106.0850", None),
    )
    .await;
    // Another farmer's device position is filed under the commune it lies in.
    send_from(
        &e.router,
        get_page("/explore?lat=10.4150&lng=106.0850", None),
        [10, 0, 0, 9],
    )
    .await;
    searches_stored(&e, 7).await;
    // A signed-in admin trying the search is not demand.
    send(&e.router, get_page("/search?q=thu+nghiem", Some(&admin))).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        scalar(&e, "SELECT count(*)::text AS v FROM search_events").await,
        "7",
        "no reload, no tab switch, no second place for one search, no admin"
    );

    assert_eq!(
        scalar(
            &e,
            "SELECT string_agg(DISTINCT coalesce(query, '-'), ',') AS v FROM search_events"
        )
        .await,
        "-,may xoi lua",
        "trimmed and lowercased"
    );
    assert_eq!(
        scalar(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM search_events WHERE ward_code = '{BINH_PHU}'"
            )
        )
        .await,
        "2"
    );
    // Moved into the report window: last week.
    exec(
        &e,
        &format!("UPDATE search_events SET created_on = {LAST_WEEK}"),
    )
    .await;
    let page = body_text(send(&e.router, get_page("/admin/demand", Some(&admin))).await).await;
    assert!(page.contains("Bà con tìm mà không thấy"));
    assert!(page.contains("“may xoi lua”"));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn taps_and_searches_older_than_any_report_become_weekly_totals() {
    let e = env_with_origin().await;
    let (business, service, _) = provider_at_cai_lay(&e, "thomay", "0911111111").await;
    // Last week's stay as they are; those of a year ago are past keeping:
    // three calls and a Zalo tap in one week, one call the week after.
    taps(&e, business, service, "call", 2).await;
    for (channel, back, n) in [
        ("call", "52 weeks", 3),
        ("zalo", "52 weeks", 1),
        ("call", "51 weeks", 1),
    ] {
        for _ in 0..n {
            exec(
                &e,
                &format!(
                    "INSERT INTO call_clicks (business_id, service_id, channel, created_on) \
                     VALUES ({business}, {service}, '{channel}', {LAST_WEEK} - interval '{back}')"
                ),
            )
            .await;
        }
    }
    exec(
        &e,
        &format!(
            "INSERT INTO search_events (query, results, created_on) VALUES \
             ('may cay', 0, {LAST_WEEK} - interval '52 weeks'), \
             ('may cay', 0, {LAST_WEEK} - interval '52 weeks'), \
             ('phun thuoc', 4, {LAST_WEEK} - interval '52 weeks'), \
             ('phun thuoc', 4, {LAST_WEEK})"
        ),
    )
    .await;

    let demand = &e.state.usecases.demand;
    let deleted = demand.roll_up_old_events(chrono::Utc::now()).await.unwrap();
    assert_eq!(deleted, 5 + 3, "the old taps and searches");
    assert_eq!(
        scalar(&e, "SELECT count(*)::text AS v FROM call_clicks").await,
        "2",
        "what a report still reads stays"
    );
    assert_eq!(
        scalar(&e, "SELECT count(*)::text AS v FROM search_events").await,
        "1"
    );
    // One row per week, business, type and channel, each week a Monday.
    assert_eq!(
        scalar(
            &e,
            "SELECT string_agg(channel || ':' || taps, ',' ORDER BY week_starts_on, channel) AS v \
             FROM call_click_weeks WHERE service_type_id IS NOT NULL \
               AND extract(isodow FROM week_starts_on) = 1"
        )
        .await,
        "call:3,zalo:1,call:1"
    );
    assert_eq!(
        scalar(
            &e,
            "SELECT searches || ' of which ' || unmet AS v FROM search_event_weeks"
        )
        .await,
        "3 of which 2",
        "the words are not kept"
    );
    // Nothing left to do: a second run changes nothing.
    assert_eq!(
        demand.roll_up_old_events(chrono::Utc::now()).await.unwrap(),
        0
    );
    assert_eq!(
        scalar(&e, "SELECT sum(taps)::text AS v FROM call_click_weeks").await,
        "5"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_business_keeps_the_ward_of_its_position() {
    let e = env_with_origin().await;
    let token = register_provider(&e.state, "nongdan", "0901234567").await;
    let ward = || async {
        scalar(
            &e,
            "SELECT coalesce(ward_code, '-') AS v FROM businesses WHERE name = 'Vườn nongdan'",
        )
        .await
    };
    let profile = |position: &str| {
        Request::put("/api/provider/profile")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, TEST_ORIGIN)
            .body(Body::from(format!(
                r#"{{"name":"Vườn nongdan","phone":"0901234567"{position}}}"#
            )))
            .unwrap()
    };
    // Placed before the wards are loaded (an older row: a profile edit now
    // needs a ward to place it in): no ward yet; loading them gives every
    // business the ward of its position.
    let by_cai_lay = r#","lat":10.415,"lng":106.085"#;
    e.t.db
        .execute_unprepared(
            "UPDATE businesses SET location = \
             ST_SetSRID(ST_MakePoint(106.085, 10.415), 4326)::geography \
             WHERE name = 'Vườn nongdan'",
        )
        .await
        .unwrap();
    assert_eq!(ward().await, "-");
    load_admin_units(&e).await;
    assert_eq!(ward().await, BINH_PHU);

    // The profile edit writes the ward with the position, and clears both.
    assert_eq!(send(&e.router, profile("")).await.status(), StatusCode::OK);
    assert_eq!(ward().await, "-");
    assert_eq!(
        send(&e.router, profile(by_cai_lay)).await.status(),
        StatusCode::OK
    );
    assert_eq!(ward().await, BINH_PHU);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_near_me_search_of_the_json_api_is_demand_too() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let admin = install_admin(&e).await;
    // The Zalo Mini App asks for what is near the farmer's phone.
    let near = |list: &str| {
        axum::http::Request::get(format!("/api/explore/{list}?lat=10.4150&lng=106.0850"))
            .body(axum::body::Body::empty())
            .unwrap()
    };
    for list in ["services", "providers"] {
        let res = send_from(&e.router, near(list), [10, 0, 0, 1]).await;
        assert_eq!(res.status(), StatusCode::OK, "{list}");
    }
    // Another farmer, same place.
    send_from(&e.router, near("services"), [10, 0, 0, 2]).await;
    searches_stored(&e, 2).await;
    // An admin trying it is not demand.
    let mut signed_in = near("services");
    signed_in
        .headers_mut()
        .insert(axum::http::header::COOKIE, admin.parse().unwrap());
    send_from(&e.router, signed_in, [10, 0, 0, 3]).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        scalar(&e, "SELECT count(*)::text AS v FROM search_events").await,
        "2",
        "the services and providers of one place are one search; no admin"
    );
    assert_eq!(
        scalar(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM search_events WHERE ward_code = '{BINH_PHU}' AND query IS NULL"
            )
        )
        .await,
        "2",
        "filed under the commune the phone is in"
    );
    e.cleanup().await;
}

// One visitor cannot inflate the searches (docs/work/fix-search-inflation):
// the same search counts once a day wherever it was made, and a visitor
// records at most a day's cap of searches.

/// The searches one visitor records in a day (AC-2), as a row count.
const SEARCHES_PER_VISITOR_PER_DAY: i64 =
    application::constants::SEARCHES_PER_VISITOR_PER_DAY as i64;

/// The visitor of these tests, another one, and the one whose search marks
/// that every search before it has landed.
const VISITOR: [u8; 4] = [10, 0, 0, 1];
const OTHER_VISITOR: [u8; 4] = [10, 0, 0, 2];
const SENTINEL_VISITOR: [u8; 4] = [10, 9, 9, 9];
const SENTINEL_WORDS: &str = "dau moc kiem tra";

/// Two points by Cai Lậy, about a kilometre apart.
const CAI_LAY_POINT: &str = "lat=10.4150&lng=106.0850";
const NEAR_CAI_LAY_POINT: &str = "lat=10.4250&lng=106.0950";

async fn count(e: &Env, sql: &str) -> i64 {
    scalar(e, sql).await.parse().unwrap()
}

/// The searches stored once all those made before have landed: waits for
/// `at_least` of them, then for a search by a fresh visitor made after them
/// all, and counts the others.
async fn settled_searches(e: &Env, at_least: i64) -> i64 {
    searches_stored(e, at_least).await;
    let sentinel = format!("/search?q={}", SENTINEL_WORDS.replace(' ', "+"));
    send_from(&e.router, get_page(&sentinel, None), SENTINEL_VISITOR).await;
    let landed =
        format!("SELECT count(*)::text AS v FROM search_events WHERE query = '{SENTINEL_WORDS}'");
    for _ in 0..100 {
        if count(e, &landed).await > 0 {
            return count(
                e,
                &format!(
                    "SELECT count(*)::text AS v FROM search_events \
                     WHERE query IS DISTINCT FROM '{SENTINEL_WORDS}'"
                ),
            )
            .await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the sentinel search was not recorded");
}

/// Two active area presets: (first, second).
async fn two_presets(e: &Env) -> (String, String) {
    let ids = scalar(
        e,
        "SELECT string_agg(id::text, ',' ORDER BY display_order, id) AS v \
         FROM (SELECT id, display_order FROM locations WHERE is_active \
               ORDER BY display_order, id LIMIT 2) l",
    )
    .await;
    let (a, b) = ids.split_once(',').expect("two active presets");
    (a.to_owned(), b.to_owned())
}

/// A word search from `who`, answered as usual (it shows its words).
async fn search_words(e: &Env, words: &str, who: [u8; 4]) {
    let path = format!("/search?q={}", words.replace(' ', "+"));
    let res = send_from(&e.router, get_page(&path, None), who).await;
    assert_eq!(res.status(), StatusCode::OK, "{words}");
    assert!(body_text(res).await.contains(words), "{words}");
}

/// The `n`th of a visitor's distinct searches.
fn nth_words(n: i64) -> String {
    format!("giong xoai {n}")
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_1_the_same_search_from_another_preset_counts_once() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let (category, _) = categories_of(&e, "service").await.remove(0);
    let (a, b) = two_presets(&e).await;
    for preset in [&a, &b, &a] {
        let res = send_from(
            &e.router,
            get_page(
                &format!("/explore?location_id={preset}&service_id={category}"),
                None,
            ),
            VISITOR,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "preset {preset}");
    }
    assert_eq!(
        settled_searches(&e, 1).await,
        1,
        "one category searched from two presets is one search"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_2_the_same_search_from_another_point_counts_once() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let (category, _) = categories_of(&e, "service").await.remove(0);
    let (preset, _) = two_presets(&e).await;
    for place in [
        CAI_LAY_POINT.to_owned(),
        NEAR_CAI_LAY_POINT.to_owned(),
        format!("location_id={preset}"),
    ] {
        let res = send_from(
            &e.router,
            get_page(&format!("/explore?{place}&service_id={category}"), None),
            VISITOR,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "{place}");
    }
    // The Mini App's near-me list, from yet another point.
    let api = Request::get(format!(
        "/api/explore/services?lat=10.4350&lng=106.1050&service_id={category}"
    ))
    .body(Body::empty())
    .unwrap();
    assert_eq!(
        send_from(&e.router, api, VISITOR).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        settled_searches(&e, 1).await,
        1,
        "one category searched from three points and a preset is one search"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_3_the_same_words_again_count_once() {
    let e = env_with_origin().await;
    for words in ["may xoi lua", "MAY Xoi lua", "may xoi lua"] {
        search_words(&e, words, VISITOR).await;
    }
    assert_eq!(settled_searches(&e, 1).await, 1, "the same words, once");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_4_a_visitor_records_at_most_the_daily_cap() {
    let e = env_with_origin().await;
    for n in 1..=SEARCHES_PER_VISITOR_PER_DAY + 1 {
        search_words(&e, &nth_words(n), VISITOR).await;
    }
    assert_eq!(
        settled_searches(&e, SEARCHES_PER_VISITOR_PER_DAY).await,
        SEARCHES_PER_VISITOR_PER_DAY,
        "the cap is recorded, not one more"
    );
    assert_eq!(
        count(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM search_events WHERE query = '{}'",
                nth_words(SEARCHES_PER_VISITOR_PER_DAY + 1)
            )
        )
        .await,
        0,
        "the one past the cap is the one left out"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_5_the_cap_counts_every_kind_of_search() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    for n in 1..=SEARCHES_PER_VISITOR_PER_DAY {
        search_words(&e, &nth_words(n), VISITOR).await;
    }
    // Past the cap, a near-me page and the Mini App's list still answer.
    let page = send_from(
        &e.router,
        get_page(&format!("/explore?{CAI_LAY_POINT}"), None),
        VISITOR,
    )
    .await;
    assert_eq!(page.status(), StatusCode::OK);
    let api = Request::get(format!("/api/explore/services?{NEAR_CAI_LAY_POINT}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send_from(&e.router, api, VISITOR).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        settled_searches(&e, SEARCHES_PER_VISITOR_PER_DAY).await,
        SEARCHES_PER_VISITOR_PER_DAY
    );
    assert_eq!(
        count(
            &e,
            "SELECT count(*)::text AS v FROM search_events WHERE query IS NULL"
        )
        .await,
        0,
        "no near-me search past the cap"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_6_parallel_searches_cannot_pass_the_cap() {
    let e = env_with_origin().await;
    let mut all = tokio::task::JoinSet::new();
    for n in 1..=SEARCHES_PER_VISITOR_PER_DAY + 1 {
        let router = e.router.clone();
        all.spawn(async move {
            let path = format!("/search?q={}", nth_words(n).replace(' ', "+"));
            send_from(&router, get_page(&path, None), VISITOR)
                .await
                .status()
        });
    }
    while let Some(status) = all.join_next().await {
        assert_eq!(status.unwrap(), StatusCode::OK);
    }
    assert_eq!(
        settled_searches(&e, SEARCHES_PER_VISITOR_PER_DAY).await,
        SEARCHES_PER_VISITOR_PER_DAY
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_7_another_visitor_is_counted_apart() {
    let e = env_with_origin().await;
    for n in 1..=SEARCHES_PER_VISITOR_PER_DAY + 1 {
        search_words(&e, &nth_words(n), VISITOR).await;
    }
    search_words(&e, "hat giong lua", OTHER_VISITOR).await;
    settled_searches(&e, SEARCHES_PER_VISITOR_PER_DAY + 1).await;
    assert_eq!(
        count(
            &e,
            "SELECT count(*)::text AS v FROM search_events WHERE query = 'hat giong lua'"
        )
        .await,
        1,
        "the other visitor's search is recorded"
    );
    assert_eq!(
        count(
            &e,
            "SELECT count(*)::text AS v FROM search_events WHERE query LIKE 'giong xoai %'"
        )
        .await,
        SEARCHES_PER_VISITOR_PER_DAY,
        "the first visitor stays at the cap"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_8_a_repeat_left_out_does_not_use_the_cap() {
    let e = env_with_origin().await;
    for n in 1..SEARCHES_PER_VISITOR_PER_DAY {
        search_words(&e, &nth_words(n), VISITOR).await;
    }
    search_words(&e, &nth_words(1), VISITOR).await;
    search_words(&e, &nth_words(SEARCHES_PER_VISITOR_PER_DAY), VISITOR).await;
    assert_eq!(
        settled_searches(&e, SEARCHES_PER_VISITOR_PER_DAY).await,
        SEARCHES_PER_VISITOR_PER_DAY,
        "the last distinct search is the cap's last"
    );
    assert_eq!(
        count(
            &e,
            &format!(
                "SELECT count(*)::text AS v FROM search_events WHERE query = '{}'",
                nth_words(SEARCHES_PER_VISITOR_PER_DAY)
            )
        )
        .await,
        1
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_9_a_failed_recording_never_fails_the_page() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    // Nowhere to write a search to.
    exec(&e, "ALTER TABLE search_events RENAME TO search_events_away").await;
    search_words(&e, "may xoi lua", VISITOR).await;
    let page = send_from(
        &e.router,
        get_page(&format!("/explore?{CAI_LAY_POINT}"), None),
        VISITOR,
    )
    .await;
    assert_eq!(page.status(), StatusCode::OK);
    let api = Request::get(format!("/api/explore/services?{CAI_LAY_POINT}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send_from(&e.router, api, OTHER_VISITOR).await.status(),
        StatusCode::OK
    );
    exec(&e, "ALTER TABLE search_events_away RENAME TO search_events").await;
    e.cleanup().await;
}

// One rule for every entry (docs/work/fix-search-recording-rule): a search is
// recorded on its first view only; paging, a tab switch and a narrowing to one
// sector are views of a search already counted. Each "records none" case is
// the only request of its visitor, so the repeat filter cannot hide a record.
// On `/explore` a `tab=` is not a switch (other pages lead in with one): the
// page passes no refinement, and the repeat filter makes a no-JS tab switch by
// the same visitor one search.

/// The words of these tests' typed searches.
const RULE_WORDS: &str = "may xoi lua";

/// `path` viewed by `who`: answered (a page past the end may redirect).
async fn view(e: &Env, path: &str, who: [u8; 4]) {
    let status = send_from(&e.router, get_page(path, None), who)
        .await
        .status();
    assert!(
        status.is_success() || status.is_redirection(),
        "{path}: {status}"
    );
}

/// The searches recorded once `paths`, viewed in turn by one fresh visitor,
/// have settled.
async fn recorded_by_views(e: &Env, paths: &[String]) -> i64 {
    for path in paths {
        view(e, path, VISITOR).await;
    }
    settled_searches(e, 0).await
}

/// The first area preset's near-me page, plus `extra` parameters.
async fn explore_preset(e: &Env, extra: &str) -> String {
    let (preset, _) = two_presets(e).await;
    format!("/explore?location_id={preset}{extra}")
}

/// The first service category's page, plus `extra` parameters.
async fn category_page(e: &Env, extra: &str) -> String {
    let (id, slug) = categories_of(e, "service").await.remove(0);
    format!("/services/category/{id}/{slug}{extra}")
}

fn typed(path: &str, extra: &str) -> String {
    format!("{path}?q={}{extra}", RULE_WORDS.replace(' ', "+"))
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_10_explore_first_view_records_one() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let path = explore_preset(&e, "").await;
    assert_eq!(recorded_by_views(&e, &[path]).await, 1);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_explore_providers_tab_after_services_records_one_in_all() {
    explore_tab_after_services_tab("providers").await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_12_explore_products_tab_after_services_records_one_in_all() {
    explore_tab_after_services_tab("products").await;
}

/// The services tab of `/explore`, then the same with `tab`, by one visitor.
async fn explore_tab_after_services_tab(tab: &str) {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let first = explore_preset(&e, "").await;
    let switched = explore_preset(&e, &format!("&tab={tab}")).await;
    assert_eq!(
        recorded_by_views(&e, &[first, switched]).await,
        1,
        "a no-JS switch to the {tab} tab by the same visitor is one search"
    );
    e.cleanup().await;
}

/// A first view of `/explore` arriving on `tab` (a lead-in from another
/// page), by a fresh visitor.
async fn explore_first_view_on_tab(tab: &str) {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let path = explore_preset(&e, &format!("&tab={tab}")).await;
    assert_eq!(
        recorded_by_views(&e, &[path]).await,
        1,
        "a first view arriving on the {tab} tab is a search"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_13_explore_page_two_records_none() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let path = explore_preset(&e, "&page=2").await;
    assert_eq!(recorded_by_views(&e, &[path]).await, 0, "paging");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_14_search_first_view_records_one() {
    let e = env_with_origin().await;
    assert_eq!(recorded_by_views(&e, &[typed("/search", "")]).await, 1);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_15_search_services_tab_records_none() {
    let e = env_with_origin().await;
    assert_eq!(
        recorded_by_views(&e, &[typed("/search", "&tab=services")]).await,
        0,
        "a tab switch is the search already counted"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_16_search_sector_narrowing_records_none() {
    let e = env_with_origin().await;
    assert_eq!(
        recorded_by_views(&e, &[typed("/search", "&sector=crop")]).await,
        0,
        "a narrowing to one sector is the search already counted"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_17_search_page_two_records_none() {
    let e = env_with_origin().await;
    assert_eq!(
        recorded_by_views(&e, &[typed("/search", "&page=2")]).await,
        0,
        "paging"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_18_category_first_view_records_one() {
    let e = env_with_origin().await;
    let path = category_page(&e, "").await;
    assert_eq!(recorded_by_views(&e, &[path]).await, 1);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_19_category_page_two_records_none() {
    let e = env_with_origin().await;
    let path = category_page(&e, "?page=2").await;
    assert_eq!(recorded_by_views(&e, &[path]).await, 0, "paging");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_20_services_first_view_records_one() {
    let e = env_with_origin().await;
    assert_eq!(recorded_by_views(&e, &[typed("/services", "")]).await, 1);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_21_services_page_two_records_none() {
    let e = env_with_origin().await;
    assert_eq!(
        recorded_by_views(&e, &[typed("/services", "&page=2")]).await,
        0,
        "paging"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_22_json_near_me_records_one_per_call() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    // The list has no pages: every call is a first view. Two farmers ask.
    for who in [VISITOR, OTHER_VISITOR] {
        let api = Request::get(format!("/api/explore/services?{CAI_LAY_POINT}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send_from(&e.router, api, who).await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(settled_searches(&e, 2).await, 2, "one per call");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_23_explore_first_view_on_providers_tab_records_one() {
    explore_first_view_on_tab("providers").await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_24_explore_first_view_on_products_tab_records_one() {
    explore_first_view_on_tab("products").await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_25_services_sector_narrowing_records_none() {
    let e = env_with_origin().await;
    assert_eq!(
        recorded_by_views(&e, &[typed("/services", "&sector=crop")]).await,
        0,
        "a narrowing to one sector is the search already counted"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_26_providers_first_view_records_one() {
    let e = env_with_origin().await;
    assert_eq!(recorded_by_views(&e, &[typed("/providers", "")]).await, 1);
    e.cleanup().await;
}
