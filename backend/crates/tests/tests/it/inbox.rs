//! /provider/inquiries: the provider's own inbox of contact requests.
//! Database tests need TEST_DATABASE_URL and `--include-ignored`.

use application::{
    authz::Actor,
    constants::{DEMAND_REPORT_MIN_COUNT, INQUIRY_KEEP_DAYS, VN_UTC_OFFSET_SECS},
    inputs::ContactInput,
};
use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use chrono::{DateTime, Duration, FixedOffset, TimeZone, Utc};
use domain::models::business::ListingRef;
use integration_tests::{
    body_text, env_with_origin, get_page, install_admin, json_body, load_admin_units, post_form,
    register_provider, send, sign_in, Env,
};
use sea_orm::{ConnectionTrait, Statement};

async fn business_of(e: &Env, who: &str) -> i32 {
    e.t.db
        .query_one(Statement::from_string(
            e.t.db.get_database_backend(),
            format!("SELECT id FROM businesses WHERE name = 'Vườn {who}'"),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap()
}

/// A farmer's request to `business_id`; returns its id.
async fn inquiry_to(e: &Env, business_id: i32) -> i32 {
    e.state
        .usecases
        .explore
        .contact_request(ContactInput {
            business_id,
            topic: "Múc bùn ao".into(),
            requester_name: "Nguyễn Văn A".into(),
            requester_phone: "0912345678".into(),
            note: Some("Ao 500 m2, cần trong tuần".into()),
            service_id: None,
            product_id: None,
            client: String::new(),
        })
        .await
        .unwrap()
        .id
}

async fn status_of(e: &Env, id: i32) -> String {
    e.t.db
        .query_one(Statement::from_string(
            e.t.db.get_database_backend(),
            format!("SELECT status FROM inquiries WHERE id = {id}"),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "status")
        .unwrap()
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_provider_sees_and_handles_the_requests_sent_to_them() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let id = inquiry_to(&e, business_of(&e, "nongdan").await).await;
    let cookie = sign_in(&e, "nongdan", "matkhau123").await;

    let dashboard =
        body_text(send(&e.router, get_page("/provider/dashboard", Some(&cookie))).await).await;
    assert!(dashboard.contains(r#"href="/provider/inquiries""#));
    assert!(dashboard.contains("1 người đang chờ bạn gọi"));

    let res = send(&e.router, get_page("/provider/inquiries", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    let html = body_text(res).await;
    assert!(html.contains("Nguyễn Văn A"));
    assert!(
        html.contains(r#"href="tel:0912345678""#),
        "one tap to call back"
    );
    assert!(
        html.contains("Ao 500 m2, cần trong tuần"),
        "the farmer's note"
    );
    assert!(html.contains("noindex"));
    // The next steps as buttons (no select); spam asks first, with no reason box.
    assert!(!html.contains("<select"));
    assert!(html.contains(r#"name="status" value="contacted""#));
    assert!(html.contains(&format!("/provider/inquiries?spam={id}#xac-nhan")));
    let html = body_text(
        send(
            &e.router,
            get_page(&format!("/provider/inquiries?spam={id}"), Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(html.contains("Đánh dấu rác yêu cầu của Nguyễn Văn A?"));
    assert!(!html.contains(r#"name="reason""#));

    let res = send(
        &e.router,
        post_form(
            &format!("/provider/inquiries/{id}/status"),
            &[("status", "contacted"), ("page", "1")],
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/provider/inquiries");
    assert_eq!(status_of(&e, id).await, "contacted");
    let audited: String =
        e.t.db
            .query_one(Statement::from_string(
                e.t.db.get_database_backend(),
                format!(
                    "SELECT action || ': ' || reason AS line FROM audit_logs \
                     WHERE entity_type = 'inquiry' AND entity_id = {id}"
                ),
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "line")
            .unwrap();
    assert_eq!(audited, "set_inquiry_status: contacted");

    // A made-up status is refused, the stored one kept.
    let res = send(
        &e.router,
        post_form(
            &format!("/provider/inquiries/{id}/status"),
            &[("status", "da-goi")],
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(status_of(&e, id).await, "contacted");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn another_providers_requests_stay_out_of_sight_and_reach() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    register_provider(&e.state, "nguoikhac", "0907654321").await;
    let id = inquiry_to(&e, business_of(&e, "nongdan").await).await;
    let other = sign_in(&e, "nguoikhac", "matkhau123").await;

    let html =
        body_text(send(&e.router, get_page("/provider/inquiries", Some(&other))).await).await;
    assert!(!html.contains("Nguyễn Văn A"));
    assert!(html.contains("Chưa có yêu cầu nào"));

    let res = send(
        &e.router,
        post_form(
            &format!("/provider/inquiries/{id}/status"),
            &[("status", "spam")],
            Some(&other),
        ),
    )
    .await;
    assert_eq!(
        res.status(),
        StatusCode::NOT_FOUND,
        "looks the same as missing"
    );
    assert_eq!(status_of(&e, id).await, "new");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn without_the_permission_there_is_no_inbox() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    inquiry_to(&e, business_of(&e, "nongdan").await).await;
    e.t.db
        .execute_unprepared(
            "DELETE FROM role_permissions WHERE permission_id = \
             (SELECT id FROM permissions WHERE code = 'own.inquiry.manage')",
        )
        .await
        .unwrap();
    let cookie = sign_in(&e, "nongdan", "matkhau123").await;

    let res = send(&e.router, get_page("/provider/inquiries", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let dashboard =
        body_text(send(&e.router, get_page("/provider/dashboard", Some(&cookie))).await).await;
    assert!(!dashboard.contains(r#"href="/provider/inquiries""#));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn a_new_request_is_emailed_to_the_provider_and_not_audited() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;

    // An address nobody confirmed is never written to: a sign-up with a
    // stranger's address must not make us email them.
    inquiry_to(&e, business).await;
    assert!(e.mail.inquiries(1).await.is_empty());

    integration_tests::confirm_email(&e, "nongdan").await;
    let id = inquiry_to(&e, business).await;

    let sent = e.mail.inquiries(1).await;
    assert_eq!(sent.len(), 1);
    let (to, notice) = &sent[0];
    assert_eq!(to, "nongdan@example.vn", "the managing account");
    assert_eq!(notice.business_name, "Vườn nongdan");
    assert_eq!(notice.requester_phone, "0912345678");
    assert_eq!(notice.topic, "Múc bùn ao");
    assert_eq!(notice.inbox_path, "/provider/inquiries");

    // A visitor's request is not an admin action.
    let audited: i64 =
        e.t.db
            .query_one(Statement::from_string(
                e.t.db.get_database_backend(),
                format!("SELECT count(*) AS n FROM audit_logs WHERE entity_id = {id}"),
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "n")
            .unwrap();
    assert_eq!(audited, 0);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn without_a_live_account_the_business_address_is_used_or_nobody() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    integration_tests::confirm_email(&e, "nongdan").await;
    e.t.db
        .execute_unprepared(&format!(
            "UPDATE users SET is_active = FALSE;              UPDATE businesses SET email = 'vuon@example.vn' WHERE id = {business}"
        ))
        .await
        .unwrap();

    // Its account is deactivated: nobody to tell, not even the address the
    // account typed for the business.
    inquiry_to(&e, business).await;
    assert!(e.mail.inquiries(1).await.is_empty());

    // A business with no account (an admin listed it): its own address.
    e.t.db
        .execute_unprepared(&format!(
            "UPDATE businesses SET owner_id = NULL WHERE id = {business}"
        ))
        .await
        .unwrap();
    inquiry_to(&e, business).await;
    let sent = e.mail.inquiries(1).await;
    assert_eq!(
        sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(),
        ["vuon@example.vn"]
    );
    e.cleanup().await;
}

// ── Retention: a request's contact details are cleared past INQUIRY_KEEP_DAYS ──
//
// The purge is `ExploreUseCase::purge_old_inquiries(now) -> Result<u64>`
// (the requests it cleared), like `purge_old_posts` and
// `roll_up_old_events`; the daily task calls it. A request is cleared when
// it was sent before the Vietnam midnight that starts the day
// `INQUIRY_KEEP_DAYS` before `now`'s Vietnam day.

/// What a farmer typed, as the database holds it ("∅" for NULL).
const TYPED: &str = "Nguyễn Văn A|0912345678|Ao 500 m2, cần trong tuần";
const CLEARED: &str = "∅|∅|∅";

async fn exec(e: &Env, sql: &str) {
    e.t.db.execute_unprepared(sql).await.unwrap();
}

async fn text(e: &Env, sql: &str) -> String {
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

/// Request `id`'s name, phone and note.
async fn personal(e: &Env, id: i32) -> String {
    text(
        e,
        &format!(
            "SELECT concat_ws('|', coalesce(requester_name, '∅'), \
             coalesce(requester_phone, '∅'), coalesce(note, '∅')) AS v \
             FROM inquiries WHERE id = {id}"
        ),
    )
    .await
}

/// Everything of request `id` that is not personal.
async fn the_rest(e: &Env, id: i32) -> String {
    text(
        e,
        &format!(
            "SELECT concat_ws('|', business_id, coalesce(service_id::text, '∅'), \
             coalesce(product_id::text, '∅'), topic, status, created_on::text, \
             coalesce(answered_on::text, '∅')) AS v FROM inquiries WHERE id = {id}"
        ),
    )
    .await
}

/// Sends request `id` (and its answer, if any) at `sql_when` instead of now.
async fn sent_at(e: &Env, id: i32, sql_when: &str) {
    exec(
        e,
        &format!(
            "UPDATE inquiries SET answered_on = answered_on + (({sql_when}) - created_on), \
             created_on = {sql_when} WHERE id = {id}"
        ),
    )
    .await;
}

/// Sends request `id` `days` days before now.
async fn aged(e: &Env, id: i32, days: i64) {
    sent_at(e, id, &format!("now() - interval '{days} days'")).await;
}

async fn purge(e: &Env, now: DateTime<Utc>) -> u64 {
    e.state
        .usecases
        .explore
        .purge_old_inquiries(now)
        .await
        .unwrap()
}

/// A request through the real form flow, with its own words.
async fn request(
    e: &Env,
    business_id: i32,
    service_id: Option<i32>,
    (name, phone, topic): (&str, &str, &str),
) -> i32 {
    e.state
        .usecases
        .explore
        .contact_request(ContactInput {
            business_id,
            topic: topic.into(),
            requester_name: name.into(),
            requester_phone: phone.into(),
            note: Some(format!("Ghi chú của {name}")),
            service_id,
            product_id: None,
            client: String::new(),
        })
        .await
        .unwrap()
        .id
}

/// The provider marks request `id` as `status` from their inbox.
async fn answer(e: &Env, cookie: &str, id: i32, status: &str) {
    let res = send(
        &e.router,
        post_form(
            &format!("/provider/inquiries/{id}/status"),
            &[("status", status)],
            Some(cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
}

/// The first admin's bearer token (for the JSON API) after `install_admin`.
async fn admin_token(e: &Env) -> String {
    e.state
        .usecases
        .auth
        .login(
            "quantri@example.vn".into(),
            "matkhau123".into(),
            integration_tests::CLIENT,
        )
        .await
        .unwrap()
        .token
}

/// The first admin's session cookie and its `Actor`.
async fn admin(e: &Env) -> (String, Actor) {
    let cookie = install_admin(e).await;
    let token = admin_token(e).await;
    let user_id = integration_tests::token_service()
        .verify(&token)
        .unwrap()
        .user_id;
    let actor = e.state.usecases.auth.actor(user_id).await.unwrap().unwrap();
    (cookie, actor)
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_1_a_request_past_keeping_loses_its_contact_details_a_newer_one_keeps_them() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    let old = inquiry_to(&e, business).await;
    let old_spam = inquiry_to(&e, business).await;
    let kept = inquiry_to(&e, business).await;
    let fresh = inquiry_to(&e, business).await;
    exec(
        &e,
        &format!("UPDATE inquiries SET status = 'spam' WHERE id = {old_spam}"),
    )
    .await;
    aged(&e, old, INQUIRY_KEEP_DAYS + 1).await;
    aged(&e, old_spam, INQUIRY_KEEP_DAYS + 1).await;
    aged(&e, kept, INQUIRY_KEEP_DAYS - 1).await;

    assert_eq!(purge(&e, Utc::now()).await, 2, "the two past keeping");
    assert_eq!(personal(&e, old).await, CLEARED);
    assert_eq!(personal(&e, old_spam).await, CLEARED, "whatever its status");
    assert_eq!(personal(&e, kept).await, TYPED, "under the keeping period");
    assert_eq!(personal(&e, fresh).await, TYPED);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_2_keeping_ends_at_a_vietnam_midnight() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    let before = inquiry_to(&e, business).await;
    let at = inquiry_to(&e, business).await;

    // 10:00 in Vietnam; the first day still kept starts at the Vietnam
    // midnight INQUIRY_KEEP_DAYS days back, 17:00 UTC the day before: both
    // requests share one UTC date, so only Vietnam days tell them apart.
    let vn = FixedOffset::east_opt(VN_UTC_OFFSET_SECS).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 11, 30, 3, 0, 0).unwrap();
    let first_kept_day = now.with_timezone(&vn).date_naive() - Duration::days(INQUIRY_KEEP_DAYS);
    let midnight = first_kept_day
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(vn)
        .unwrap()
        .with_timezone(&Utc);
    let at_sql = |t: DateTime<Utc>| format!("'{}'::timestamptz", t.to_rfc3339());
    sent_at(&e, before, &at_sql(midnight - Duration::seconds(1))).await;
    sent_at(&e, at, &at_sql(midnight)).await;

    assert_eq!(purge(&e, now).await, 1);
    assert_eq!(
        personal(&e, before).await,
        CLEARED,
        "sent the last second of the day before"
    );
    assert_eq!(
        personal(&e, at).await,
        TYPED,
        "sent at the midnight starting the last kept day"
    );
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_3_a_cleared_request_keeps_its_row_its_lead_and_its_review() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let (business, service, _) =
        crate::demand::provider_at_cai_lay(&e, "nongdan", "0901234567").await;
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let id = request(
        &e,
        business,
        Some(service),
        ("Chú Tư", "0912345678", "Múc bùn ao"),
    )
    .await;
    answer(&e, &provider, id, "closed").await;
    let business_id = business.to_string();
    let res = send(
        &e.router,
        post_form(
            "/reviews",
            &[
                ("business_id", &business_id),
                ("reviewer_name", "Chú Tư"),
                ("reviewer_phone", "0912345678"),
                ("rating", "4"),
                ("comment", "Múc kỹ, đúng hẹn"),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    exec(&e, "UPDATE reviews SET is_visible = TRUE").await;
    aged(&e, id, INQUIRY_KEEP_DAYS + 1).await;

    let (cookie, actor) = admin(&e).await;
    let listing = ListingRef::Service {
        business_id: business,
        id: service,
    };
    let review_sql =
        "SELECT concat_ws('|', inquiry_id, is_visible, rating, comment) AS v FROM reviews";
    let rest = the_rest(&e, id).await;
    assert!(!rest.ends_with("|∅"), "answered: {rest}");
    let review = text(&e, review_sql).await;
    assert!(review.ends_with("|t|4|Múc kỹ, đúng hẹn"), "{review}");
    let leads = e
        .state
        .usecases
        .admin
        .listing_activity(&actor, listing)
        .await
        .unwrap()
        .inquiries;
    assert_eq!(leads, Some(1));

    assert_eq!(purge(&e, Utc::now()).await, 1);
    assert_eq!(personal(&e, id).await, CLEARED);
    assert_eq!(
        the_rest(&e, id).await,
        rest,
        "the row is the same but for its contact"
    );
    assert_eq!(
        text(&e, review_sql).await,
        review,
        "the review stays, shown"
    );
    assert_eq!(
        e.state
            .usecases
            .admin
            .listing_activity(&actor, listing)
            .await
            .unwrap()
            .inquiries,
        leads,
        "still a lead"
    );
    // The review list, whose sign compares the request's phone, still renders.
    let res = send(&e.router, get_page("/admin/reviews", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_text(res).await.contains("Múc kỹ, đúng hẹn"));
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_4_the_purge_leaves_the_demand_report_as_it_was() {
    let e = env_with_origin().await;
    load_admin_units(&e).await;
    let (business, service, _) =
        crate::demand::provider_at_cai_lay(&e, "nongdan", "0901234567").await;
    // Inside the report's weeks, from as many people as a figure needs to
    // be shown; none old enough to clear.
    for n in 0..DEMAND_REPORT_MIN_COUNT {
        let id = request(
            &e,
            business,
            Some(service),
            ("Chú Tư", &format!("091234567{n}"), "Múc bùn ao"),
        )
        .await;
        sent_at(&e, id, crate::demand::LAST_WEEK).await;
    }
    // One old enough, from one of them.
    let old = request(
        &e,
        business,
        Some(service),
        ("Chú Tư", "0912345670", "Múc bùn ao"),
    )
    .await;
    aged(&e, old, INQUIRY_KEEP_DAYS + 1).await;
    install_admin(&e).await;
    let token = admin_token(&e).await;
    let report = || async {
        let req = Request::get("/api/admin/reports/demand")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        json_body(send(&e.router, req).await).await
    };
    let before = report().await;
    assert_eq!(
        before["rows"][0]["inquiries"]["value"], DEMAND_REPORT_MIN_COUNT,
        "a figure the report shows"
    );

    assert_eq!(purge(&e, Utc::now()).await, 1);
    assert_eq!(personal(&e, old).await, CLEARED);
    assert_eq!(report().await, before, "every figure of every week");
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_6_the_inbox_and_the_admin_list_show_a_cleared_request_without_its_contact() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    let cleared = request(
        &e,
        business,
        None,
        ("Trần Thị Cũ", "0987654321", "Sửa máy bơm cũ"),
    )
    .await;
    let fresh = inquiry_to(&e, business).await;
    aged(&e, cleared, INQUIRY_KEEP_DAYS + 1).await;
    assert_eq!(purge(&e, Utc::now()).await, 1);

    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let (admin, _) = admin(&e).await;
    let gone = [
        "Trần Thị Cũ",
        "0987654321",
        "0987 654 321",
        "Ghi chú của Trần Thị Cũ",
    ];
    for (cookie, list) in [
        (&provider, "/provider/inquiries"),
        (&admin, "/admin/inquiries"),
    ] {
        for lang in ["", "; lang=en"] {
            let res = send(&e.router, get_page(list, Some(&format!("{cookie}{lang}")))).await;
            assert_eq!(res.status(), StatusCode::OK, "{list}{lang}");
            let html = body_text(res).await;
            assert!(html.contains("Sửa máy bơm cũ"), "{list}{lang}: listed");
            for word in gone {
                assert!(!html.contains(word), "{list}{lang}: {word} is gone");
            }
            assert!(
                !html.contains(r#"href="tel:""#),
                "{list}{lang}: no call button to nobody"
            );
            assert_eq!(
                html.matches(r#"href="tel:0912345678""#).count(),
                1,
                "{list}{lang}: the fresh request's call button only"
            );
        }
        // Its spam confirmation, named by the sender, still renders.
        let res = send(
            &e.router,
            get_page(&format!("{list}?spam={cleared}"), Some(cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "{list}?spam");
    }
    assert_eq!(personal(&e, fresh).await, TYPED);
    e.cleanup().await;
}

#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_8_the_purge_run_again_changes_nothing() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    let old = inquiry_to(&e, business).await;
    let fresh = inquiry_to(&e, business).await;
    aged(&e, old, INQUIRY_KEEP_DAYS + 1).await;

    assert_eq!(purge(&e, Utc::now()).await, 1);
    let rest = the_rest(&e, old).await;
    assert_eq!(purge(&e, Utc::now()).await, 0, "nothing left to clear");
    assert_eq!(personal(&e, old).await, CLEARED);
    assert_eq!(the_rest(&e, old).await, rest);
    assert_eq!(personal(&e, fresh).await, TYPED);
    e.cleanup().await;
}

/// TC-11 (AC-3, AC-4): the inbox offers the review link to send only for an
/// answered request it can still reach: a cleared one could bring no review.
#[tokio::test]
#[ignore = "needs TEST_DATABASE_URL"]
async fn tc_11_a_cleared_answered_request_offers_no_review_link() {
    let e = env_with_origin().await;
    register_provider(&e.state, "nongdan", "0901234567").await;
    let business = business_of(&e, "nongdan").await;
    let provider = sign_in(&e, "nongdan", "matkhau123").await;
    let cleared = inquiry_to(&e, business).await;
    let live = inquiry_to(&e, business).await;
    answer(&e, &provider, cleared, "closed").await;
    answer(&e, &provider, live, "contacted").await;
    // The review link's anchor, one per share button the inbox offers.
    let review_links = || async {
        let res = send(&e.router, get_page("/provider/inquiries", Some(&provider))).await;
        assert_eq!(res.status(), StatusCode::OK);
        body_text(res).await.matches("#danh-gia-list\"").count()
    };
    assert_eq!(review_links().await, 2, "both answered: both offer it");

    aged(&e, cleared, INQUIRY_KEEP_DAYS + 1).await;
    assert_eq!(purge(&e, Utc::now()).await, 1);
    assert_eq!(personal(&e, cleared).await, CLEARED);
    assert_eq!(review_links().await, 1, "only the request still reachable");
    e.cleanup().await;
}
