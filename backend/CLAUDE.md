# Backend

Backend-wide context and rules. The project overview is the root `CLAUDE.md`.

## Domain Model

### Core Entities

| Entity | Key Fields | Notes |
| --- | --- | --- |
| `roles` | id, code, name, is_active | Codes: `admin`, `provider`, `partner` |
| `users` | id, email, password_hash, full_name, role_id, is_active, failed_login_attempts, locked_until, email_verified_at, sessions_valid_after, is_demo | Soft-deletable; named by its email alone (no username since `m20261127_000008_account_email`); `is_demo`: an account of the demo data at volume |
| `sectors` | id, code (UNIQUE), name (UNIQUE), icon, display_order, is_active, is_demo | What the platform serves ("ngành": trồng trọt, chăn nuôi, thuỷ sản), kept by the admin; `code` made from the name once, never changed (the sector cookie and `sector=` carry it); the other tables' `sector` columns point to it |
| `commodities` | id, name (UNIQUE), sector, icon, display_order, price_fresh_days, is_active, is_demo | What a farmer raises ("cây trồng, vật nuôi": lúa, sầu riêng, heo, tôm); fixes the sector of its crops and of the supplies for it; `price_fresh_days` (1–60, default 14) how long a price of its crops stays on the board |
| `service_types` | id, name, slug, icon, display_order, sector?, is_active, is_demo | What a provider is hired for ("loại dịch vụ"); `sector` none = every sector |
| `supply_types` | id, name, slug, icon, display_order, sector?, is_active, is_demo | What a provider sells ("loại vật tư"); one id sequence (`catalogue_type_ids`) with `service_types`, so a bare id names one row of either |
| `businesses` | id, name, phone, email, description, address, lat, lng, ward_code, is_verified, is_active | Provider/business listing; `ward_code` the ward of its position, written with it |
| `services` | id, business_id, service_type_id, name, description, price_note, is_active, image_file_id | Offered by a business; `is_active` is admin's |
| `products` | id, business_id, supply_type_id, commodity_id?, name, description, price, unit, is_active | Supplies ("vật tư") a business sells; `commodity_id` what it is for (lúa giống ST25: Lúa), none = every one |
| `inquiries` | id, business_id, service_id, product_id, topic, requester_name, requester_phone, note, status, answered_on | Statuses: `new`, `contacted`, `closed`, `spam`; about a service or a supply of its own business, never both |
| `reviews` | id, business_id, inquiry_id, reviewer_name, reviewer_phone_hash, rating (1–5), comment, reply, replied_at, is_visible | Hidden until an admin shows it |
| `call_clicks` | id, business_id, service_id, product_id, channel, created_on | Call / Zalo taps (`call`, `zalo`); never who |
| `password_reset_tokens` | id, user_id, token, expires_at, used_at | Single-use, 1-hour TTL |
| `email_verification_tokens` | id, user_id, token_hash, expires_at, used_at | Single-use, 24-hour TTL; stamps `users.email_verified_at` |
| `search_events` | id, query, service_type_id?, supply_type_id?, ward_code, results, created_on | What was searched and in which ward; never who |
| `call_click_weeks`, `search_event_weeks` | week_starts_on, (business_id, channel, taps) / (ward_code, searches, unmet, is_demo), service_type_id?, supply_type_id? | Taps and searches older than `EVENT_KEEP_WEEKS`, counted by week; the rows they were counted from are deleted |
| `partners` | id, name, kind, contact_name, phone, email, account_id, is_active | Kinds: `brand`, `dealer`, `cooperative`, `exporter` |
| `partner_contracts` | id, partner_id, province_code, ward_code?, starts_on, ends_on, monthly_fee (+ `partner_contract_service_types`, `partner_contract_supply_types`, `partner_sponsored`) | A whole province or one ward of it; in force between its dates while the partner is on |
| `provinces` | code (official, 2 digits), name, full_name, unit_type, center, is_active | The 34 since 1 July 2025; loaded from the bundled dataset, never deleted |
| `wards` | code (official, 5 digits), province_code, name, full_name, unit_type, center, boundary, is_active | 3 321 wards, communes, special zones; `boundary` a simplified `GEOGRAPHY(MULTIPOLYGON)` |
| `crops` | id, commodity_id, name (UNIQUE), unit, display_order, is_active, is_demo | Farm produce ("nông sản") on the price board: a variety or grade of one commodity ("Lúa ST25", "Heo hơi"); demo ones from `/setup/seed`, hidden never deleted |
| `crop_prices` | id, crop_id, location_id, observed_on, price_low, price_high, note | One per crop × area × day (again replaces it) |
| `job_posts` | id, service_type_id, location_id, location, description, requester_name, requester_phone, status | Statuses: `open`, `closed`, `spam`; never public |
| `alert_kinds` | id, code (UNIQUE), name (UNIQUE), icon, display_order, is_active, is_demo | What an alert warns of (dịch bệnh, xâm nhập mặn, thời tiết), kept by the admin like the sectors (same columns, `CodedUseCase`) |
| `alerts` | id, kind, sector?, province_code?, title, body, starts_on, ends_on, is_active | `kind` one of `alert_kinds` (by code); never deleted, turned off |
| `posts` | id, kind (`news` / `guide`), title, summary, body (Markdown), cover_file_id?, sector?, province_code?, commodity_id? (each SET NULL), status (`draft`, `published`, `hidden`), published_on (the first publication), is_pinned, is_demo | Articles: the news and the guides, written by an admin |
| `platform_settings` | key (PK, dotted: `jobs.open_days`), value (text), updated_on, updated_by | The settings an admin moved off their defaults (`application::settings`); no row = the default; never seeded |
| `info_pages`, `info_page_revisions` | code (UNIQUE, the address), title, icon, stage (`on` / `preview` / `off`), in_footer, footer_group (`about` / `policy`), display_order, is_demo / page_id, body (Markdown), effective_on, change_note | The information pages (terms, policies, rules, contact, the legal entity); a version is never edited, the one in force is the latest whose day has come |

### Geo Query Pattern

PostGIS `GEOGRAPHY` type (not `GEOMETRY`) is used so distance calculations are in metres on the spheroid. Coordinates are stored as `lat`/`lng` decimal columns plus a computed geography expression, or via `ST_GeographyFromText`.

Point WKT format: `SRID=4326;POINT(<lng> <lat>)` — **longitude comes first**.

```sql
ST_DWithin(location, ST_GeographyFromText($1), $radius_metres)
```

GIST index on `businesses.location` makes radius queries O(log n).

---

## Security Model

- **JWT expiry:** 1 hour
- **Browser sessions:** httpOnly `auth_token` (the JWT) + `refresh_token` cookies, `SameSite=Lax`; behind TLS `Secure` and named `__Host-auth_token` / `__Host-refresh_token`, so no other site under the domain can plant one (`CookiePolicy::session_name` / `refresh_name`, `AppState.cookies`: every reader takes the names from there). Refresh tokens last `REFRESH_TOKEN_DAYS` (30), are stored as SHA-256 hashes, rotate on every use; a spent one reused after 30 s revokes its whole family. `session::renew` renews an expired access token before any handler runs. `POST /logout` (and `/admin/logout`) ends the family. A password change or reset ends every other session at once: it sets `users.sessions_valid_after`, and access tokens issued before it (`iat`) are refused.
- **Password reset token TTL:** 1 hour, single-use, stored as a SHA-256 hash; the link is spent, the password stored and the account's other links retired in one transaction (`reset_password_with_token`), and a made-up link is refused before the password is hashed; expired links are purged with the expired refresh tokens; at most `PASSWORD_RESET_LINKS_MAX` valid links per account, and the email is sent in the background so a known address answers as fast as an unknown one
- **Account lockout:** per client: `LOGIN_FAIL_MAX_ATTEMPTS` (5) wrong passwords from one address (an IPv6 /64) keep that client out of that account for `LOGIN_LOCK_MINUTES` (15), in memory (`repeats::WindowCounter`), while the owner elsewhere still gets in; the account itself locks only after `LOGIN_FAIL_ACCOUNT_MAX_ATTEMPTS` (50) from every client together (`users.locked_until`). The use case is told the client by `client_ip::client_key`, never stored
- **Sign-in name:** an account is named by its email alone (stored lower-cased, UNIQUE): the sign-in box, the "assign an account" forms (`account_rules::account_for_role`) and the JSON API take it; pages show the full name, else the email (`domain::models::user::display_name`, `sql::account_name` in queries). A box that is not an address is `invalid_email` before anything is looked up, never counted. The session answers with the stored address
- **Login answers:** a wrong password is always `invalid_credentials`, after the same bcrypt check (an unknown email is verified against a decoy hash); only the right password is told `account_deactivated` / `account_locked`. Guesses at a locked or deactivated account are not counted
- **First admin:** with `SETUP_TOKEN` set, `/setup` and `POST /api/admin/setup` need it (`setup_token_invalid`); in production (`APP_ENV=prod`) startup refuses while there is no admin and no token, and refuses without `SMTP_HOST`
- **Access tokens end with their session:** every JWT carries its session id (`sid`, the refresh-token family; `TokenService::mint` takes no token outside one, and a token without `sid` is `invalid_token`), and `session_actor` refuses it once the family is revoked (`family_live`): logout (`/logout`, or `DELETE /api/auth/tokens` for a bearer), a password change, a reused refresh token and an admin deactivating the account (`revoke_user` + `sessions_valid_after`) all take effect on the next request. Login, sign-up and first-admin setup start the session in the use case (`LoginResponse.session`): a page puts both tokens in cookies, the JSON API answers only the access token
- **Consent:** once the admin has the terms (`/info/dieu-khoan-su-dung`) and the personal data policy (`/info/chinh-sach-du-lieu-ca-nhan`, `info_pages::SIGNUP_CONSENT`) on, a sign-up (page and `POST /api/users`, `accepted_terms`) must tick them (`consent_required`) and `consents` keeps the very versions it accepted (`InfoPageRepositoryTrait::on_in_force`, `record_consents`; gone with the account). A farmer's form (contact, review, hire request) has no box: one line under it names the policy (`molecules/consent_note.html`, `Shell::data_policy`, only while the page is shown)
- **Email confirmation:** a sign-up's address is unconfirmed (`users.email_verified_at`) until the emailed link's form is posted (`/verify-email`: the GET only shows the button; token stored as SHA-256, single-use, `EMAIL_VERIFICATION_EXPIRY_HOURS`, at most `EMAIL_VERIFICATION_LINKS_MAX` valid at once; `/account` offers it again). Accounts an admin creates start confirmed. A notice to a business (`sql::notice_email`, the one definition: contact requests, job posts) goes to its managing account's address only once confirmed, to the business's own address only when it has no account
- **Who is calling** (`find_actor`: account, permissions, `sessions_valid_after`) is read from the primary database, never `DATABASE_READ_URL`
- **Password:** at least 8 characters, at most 72 bytes (bcrypt ignores the rest), not on `application/src/common_passwords.txt` nor one character repeated (`password_too_common`)
- **Job posts per client:** at most the `jobs.posts_per_client_per_day` setting from one address a day (`job_post_daily_limit`, 429), on top of the cap per phone
- **Sign-ups per client:** a sign-up says whether its email is taken, so one address (`client_ip::client_key`, hashed in memory) tries at most `SIGNUP_ATTEMPTS_PER_CLIENT` valid sign-ups in `SIGNUP_CLIENT_WINDOW_SECS` (`signup_daily_limit`, 429; a form refused for its own mistakes is not counted). A constant, never a setting
- **Contact requests per client:** one address (`client_ip::client_key`, hashed with the provider in memory) sends one provider at most `CONTACT_REQUESTS_PER_CLIENT_AND_PROVIDER` requests in `CONTACT_CLIENT_WINDOW_SECS` (`contact_daily_limit`, 429; the page form says it in the sheet): each emails the provider and counts as a lead. Per provider, never per address alone, since carriers share one address among many phones (CGNAT). A constant, never a setting
- **Password change:** `/account/password`, `PATCH /api/users/me/password` and the email change (`/account/email`, `POST /api/users/me/email`) are on the auth budget, and `LOGIN_FAIL_MAX_ATTEMPTS` wrong current passwords for one account, on either, stop the checks for `LOGIN_LOCK_MINUTES` (`too_many_requests`, before bcrypt), so a session in other hands cannot guess the password it does not have; a right one clears the count
- **Review signs:** `/admin/reviews` marks a review whose contact request came from the business's own phone, that was written within the `listings.review_suspect_minutes` setting of it, or whose request the provider marked answered within that window (`inquiries.answered_on`, the first time it was marked `contacted` or `closed`; `AdminReviewDto::suspect`, `quick_answer`), for the moderator to weigh before showing it
- **Database roles:** the schema belongs to `agri_owner`, which only runs the migrations at startup (`MIGRATION_DATABASE_URL`); the server answers as `agri_app`, rows only (`deploy/db-init/roles.psql`, tested by `it/database.rs` `the_app_role_cannot_change_the_schema`). Runtime code never changes the schema
- **CI:** every GitHub Action is pinned to a commit SHA, its tag in a comment. `.github/workflows/audit.yml` runs `cargo audit`, `cargo deny check bans licenses sources` (`backend/deny.toml`: permissive licenses only, crates.io only, no wildcard versions; its advisories check stays off until chrono, unmaintained, is replaced) and `npm audit` (islands, Mini App) on every change and weekly; an advisory is ignored only in `backend/.cargo/audit.toml` (and `deny.toml` alike), with the reason (never compiled, or input that is not an attacker's). The deploy (`deploy.yml`) runs only for a passed CI push to this repository or by hand, never for a pull request's run (a convention test reads its condition). The Mini App's `overrides` lift zmp-ui's react-router and zmp-vite-plugin's vite to fixed releases (its README)
- **JWT secret:** at least 32 bytes; startup refuses a shorter one
- **Permissions:** granted to roles only (`role_permissions`); default grants applied once, so revocations stick. Only a role with `any_permission` (the admins) can be granted every key; the others take only the keys meant for them (`catalogue::grantable`, `permission_not_for_role`; the grid disables the rest): the provider role is every sign-up
- **Changing the account:** `/account` (every frame) changes the name (`update_profile`, no password), the email and the password, and signs out the other devices (`end_other_sessions`). The email moves only through the link sent to the new address (`request_email_change`: the current password, then `email_verification_tokens.new_email`; the old address keeps signing in and getting notices until it is opened); opening it confirms the new one, spends every other confirmation and reset link of the account in the same transaction, and tells the former address, when it was confirmed, the new one masked (`mask_email`). Whether the new address has an account is never said (nothing is sent; the link would be `email_taken`). The password change and the email change count wrong current passwords together (`reauth_key`), `LOGIN_FAIL_MAX_ATTEMPTS` in `LOGIN_LOCK_MINUTES`. An admin (`user.update`, never on their own account) corrects another's name and email the same way (`admin_update_user`: the move waits for the link) and has a reset link sent (`admin_send_password_reset`): an admin never sets or learns a password. Assigning a record to an existing account needs its email confirmed (`account_email_unconfirmed`): anyone may sign up with a stranger's address
- **Rate limiting:** per client address (behind `TRUSTED_PROXY_HOPS` proxies; an IPv6 client is its /64, `rate_limit::budget_key`): auth 10/min (the password change too), public writes 30/min, searches 240/min (`/search`, `/explore`, the JSON provider / service / product lists), signed-in writes 120/min, uploads 20/min, map tiles 600/min. Every request but an upload is given up on after `REQUEST_TIMEOUT_SECS` (`request_timed_out`)
- **Security headers:** `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy` (`geolocation=(self)` for near me, camera, microphone, payment and usb off), `Content-Security-Policy`, `Strict-Transport-Security` (HTTPS only)
- **Logs hold no one's address:** email logs name the recipient masked (`mask_email`), its SMTP error text too
- **Providers' phones against harvesting:** no public JSON answer carries one (`ExploreUseCase::clear_phones`) but the near-me service list the Zalo Mini App calls from; that list and every page give one visitor (the client address, an IPv6 /64, hashed in memory) the phones of at most `PHONES_PER_VISITOR_PER_DAY` (100) distinct businesses in `PHONE_CAP_WINDOW_SECS`, and one IPv6 /48 (`PHONE_CAP_IPV6_BLOCK_BITS`, `client_ip::block_key`) at most `PHONES_PER_BLOCK_PER_DAY` (500), the visitor checked first (`ExploreUseCase::phone_viewer` resolves the viewer once per request, `apply_phone_cap`, `repeats::DistinctCounter`; a business already shown stays shown; pages and the JSON API through `middleware::phones::{Phones, capped, cap_one}` and `pages::cards::{rated_services, rated_providers}`). At most `PHONE_CAP_KEYS_MAX` visitors and blocks are remembered: past it a new one is shown no phone (fails closed, bounded memory). The near-me JSON answers `Cache-Control: private, no-store`. Never capped: `provider.manage`, a provider on its own business, no client known. Past the cap a card's call button leads to the listing's page, a listing's page shows a note beside its contact form (`molecules/call_button.html` with no phone), the Mini App the hire-request way. A visitor's first refusal in a window logs one warning with how many were capped, never who. Constants, never settings. Cloudflare's rate rule and Bot Fight Mode in front: `deploy/README.md` §9
- **CORS:** configured via environment variable (`CORS_ORIGINS`). Those origins may also send non-GET requests, but only without a session cookie (`origin::Origins`: `own` is `APP_URL`, `api` the CORS list): the Zalo Mini App's host is shared by every Mini App, so a page there never acts as someone signed in here
- **Sign-in audit:** `AuthUseCase` publishes `Change::Auth` events for the account concerned (`login`, `login_failed`, `change_password`, `reset_password`, `refresh_token_reused`, `verify_email`, `request_email_change`, `change_email`, `update_profile`, `end_other_sessions`, `send_password_reset`; the last three also by an admin, audited as them), which the audit log stores like any admin action; a guess at an email nobody has is about no account and is not logged
- **Request ids:** a client's `x-request-id` is kept only when it is a plain id (letters, digits, `-`, `_`, at most `REQUEST_ID_MAX_LEN`); otherwise the server makes its own
- **CSV exports:** a cell that would start a formula (`=`, `+`, `-`, `@`) gets a leading apostrophe (`csv_field`)

---

## Development Guidelines

### Backend (Rust)

- Layered architecture is strict: handlers call use cases; use cases call repository traits; infrastructure implements traits. Never skip a layer.
- Sea-ORM entities are in `infrastructure/src/entities/`; never define raw SQL structs that duplicate an entity.
- Business rules and validation belong in use cases (`application/src/validation.rs` for shared rules), not in handlers or request structs.
- Every failure is a `domain::Error` with an `ErrorCode`. Never put user-facing text in Rust: add the code to `domain/src/error.rs` and its Vietnamese text to `web/locales/vi.toml` `[errors]` (a test fails if either is missing). Never build an error response with an ad-hoc status code.
- Handlers extract with `ApiJson` / `ApiPath` / `ApiQuery` from `web::extract`, never axum's own, so malformed input gets a coded error.
- Environment variables are read only in `web/src/startup.rs`; everything else receives configuration as arguments.
- `build_state` takes a `Wiring` (the adapters and settings) and builds the exact production graph; tests pass the same adapters except bcrypt at `BcryptPasswordHasher::MIN_COST` and one `Views` shared by the whole test process (`integration_tests::views`).
- Integration tests are one binary (`crates/tests/tests/it/`, each file a module of `main.rs`; a convention test fails on a file elsewhere or undeclared). Third-party crates build at `opt-level = 2` in dev and every crate with line tables only (`[profile.dev]`); `CARGO_PROFILE_DEV_DEBUG=full` for a debugger session.
- Keep internal logs in English.
- All location data uses **SRID 4326** (WGS84). Never mix geometry and geography types in the same query.
- Phone number pattern for Vietnamese mobile: `0\d{9}` (10 digits starting with 0).
- Radius validation bounds: 100 m minimum, 50 000 m maximum.
- Repository queries use Sea-ORM's query builder (`find`, `update_many`, `Query::select` subqueries, `lock_exclusive` in a transaction), not raw SQL strings; `Expr::cust_with_values` only for a PostGIS fragment the builder cannot express.
- Every list sort ends with an `id` tiebreaker, and price sorts put unpriced products last, so pages never repeat or skip rows.
- The feature rules continue in `crates/application/CLAUDE.md`; scale, migrations and demo data in `crates/infrastructure/CLAUDE.md`.

### Backend — DDD / Layer Integrity Rules

These rules were codified after a full architectural review. Violations are compile-time detectable — enforce them on every PR.

**Layer dependency direction** (dependencies may only point inward):

```
middleware / handlers  →  application (use cases, ports)  →  domain  ←  infrastructure
```

**Domain types**

- `UserRole` lives in `domain/src/models/role.rs`. No other layer redefines role semantics. Handlers and use cases both import `UserRole` from the domain — never from middleware.
- A domain model struct that is used as input to a use case must carry every field that the use case needs to enforce a business rule. Never rely on a silent SQL `WHERE` filter to enforce a domain invariant that belongs in the use case (e.g. `is_active` on `UserCredentials`).

**Application layer (`application/`)**

- Use cases depend only on domain models, repository traits, and the port traits in `application/src/ports.rs`. Never import from `middleware::`, `handlers::`, or concrete infrastructure types (e.g. `jsonwebtoken`, `bcrypt`).
- Infrastructure concerns that a use case needs (password hashing, token minting) must be abstracted behind a port trait in `application/src/ports.rs` and injected via `Arc<dyn PortTrait>` in the constructor — same pattern as repository traits.
- Shared validation rules live in `application/src/validation.rs` and return coded errors; forms collect them with `domain::Validation` so every bad field is reported at once. Never scatter the same rule as a private function in multiple use case files.
- Before any `user_repo.update_role()` call, check the code against an active row in `roles`, so arbitrary strings never reach the role column.

**Middleware layer (`middleware/`)**

- Middleware only finds out who is calling (`MaybeActor`, from the bearer token or the `auth_token` cookie); it never decides access. Handlers that need a session call `require_actor`, then pass `&actor` to the use case.
- Every state-changing use case, and every admin read, starts with `actor.require(PERM_...)?`. Permission keys live in `application/src/catalogue.rs`. Never compare role names: a convention test rejects it, and another fails when a use case taking an `Actor` checks nothing.
- Permissions are loaded from the database on every request, so a revocation or a deactivated account takes effect on the next request, not when the token expires.
- Non-GET requests with a foreign `Origin` are refused (`cross_origin_request`); `APP_URL` is allowed always, a `CORS_ORIGINS` origin only on a request without a session cookie.
- Public call buttons are `molecules/call_button.html`: a plain `tel:` link that Alpine `callBeacon` counts with `sendBeacon` to `/api/explore/calls` (uncounted without JS); its label is always the phone number, and it is drawn only for a phone the visitor may be shown (past the daily phone cap a card gets a "Liên hệ" link to its listing, a detail page a note beside its contact form). One visitor's taps on the same business and channel within `CALL_REPEAT_SECS` are one lead (`repeats::RepeatFilter`, the same in-memory filter as repeated searches; a visitor is `client_ip::client_key`, an IPv6 client its /64, and a stale session cookie is nobody). Detail pages (provider, service, product) add `molecules/zalo_button.html` beside it: a link to the Zalo chat with the same number (`zalo` filter, `ZALO_CHAT_URL`), counted by the same beacon with `data-call-channel="zalo"`; cards keep the one call button. Counts cover `CALL_STATS_DAYS` across both channels (admin dashboard total, the provider's own on their dashboard), and the admin dashboard's weekly table is the demand report's (one definition of a lead); a signed-in visitor's taps are never stored (every account is an admin, a provider or a partner); nothing about the caller is stored.
- Domain events (`domain/src/events.rs`) are published after a change is stored; the audit log is a subscriber. A record's admin page (provider, service, supply) reads its latest `HISTORY_SHOWN` entries back (`AdminUseCase::history` with `HistoryOf`, the permission of that page; `molecules/history_list.html`: a "history" card, and under a hidden / switched-off / verified state the entry that explains it), each worded by its audit code (`[text.audit]`, the code itself for one with no words). The verification block lists what to check before granting the badge (position, a shown service, then the phone call and real photos only the admin can tell). New side effects (notifications, webhooks) subscribe; use cases do not call them. A visitor's event (a farmer's inquiry) has no `actor_id` and is not audited; the inquiry subscriber emails the provider (the managing account, else the business's address) in a background task, linking to `/provider/inquiries`.

**Infrastructure layer (`infrastructure/`)**

- Concrete library types (`jsonwebtoken`, `bcrypt`, Sea-ORM) are confined to `infrastructure/`. Implement the port traits from `application/src/ports.rs` here.
- Uploads never reach storage as sent: `MediaUseCase` passes them through the `ImageProcessor` port (type sniffed from bytes, pixel cap checked before decoding, re-encoded as JPEG, EXIF dropped). Storage is the `FileStorage` port (`R2_ACCOUNT_ID` and its bucket and token, else `GCS_BUCKET`, else `UPLOAD_DIR`). Templates link images only with `file_url(id=…, variant="thumb")`. Old images are deleted by the file-cleanup event subscriber, never inline. Products and services each have one optional image, replaced through `MediaUseCase::swap_image`. The platform's logo and browser icon (`brand.logo`, `brand.icon`, `SettingKind::Image`) are uploaded on the settings page only, in the identity tab's one multipart form with its words (`POST /admin/settings/brand`, `SettingsUseCase::save_brand`: every broken box at once, the images stored before the one audited write, discarded if it fails; `ApiMultipart::into_form_files`; a typed file id is `setting_is_an_image`; "back to defaults" never deletes an upload, each is removed behind its own confirmation), through `ImageProcessor::process_icon`: never SVG, at least `ICON_MIN_SIDE`, PNG squares: `ICON_THUMB_SIDE` with its transparency (the bars, the tab), `ICON_MAIN_SIDE` on white with a margin (the home screen: iOS paints transparency black); the file a change stops using rides on `Change::SettingsChanged.released` to the cleanup subscriber. An uploaded logo shows on a white rounded tile (`brand-logo--upload`), the name always written beside it; `/favicon.ico` redirects to the icon (else the logo) for an hour.
- A write that can hit a UNIQUE constraint maps the failure with `repositories::unique_or_internal` to a field error (e.g. `slug_taken`), never a 500.
- The schema holds its own rules; the use case's check before a write is for the message, never the only guard. A row that stores a parent and something of that parent references both columns (`add_reference`: an inquiry's or a tap's service and supply are its own business's, a review's contact request was sent to the business reviewed, a contract's ward is in its province); two optional references of which a row names one have a CHECK (`at_most_one`: what an inquiry or a tap is about, a search's type filter); `service_types` and `supply_types` keep their ids and slugs apart by trigger (`OFFER_TYPE_DISTINCT`, raised as a unique violation); a name is never blank (`not_blank`); emails are stored lower-cased, codes and slugs match `SLUG_PATTERN`, hashes are 64 hex digits. A new table follows the same rules, and `it/database.rs` (`the_schema_refuses_rows_that_contradict_each_other`) gets its cases.
- `JwtTokenService` (in `infrastructure/src/jwt_token_service.rs`) is the only file that calls `jsonwebtoken::encode`. `BcryptPasswordHasher` (in `infrastructure/src/bcrypt_password_hasher.rs`) is the only file that calls `bcrypt::hash` / `bcrypt::verify`.

**Errors (`domain/src/error.rs`, `web/src/error_response.rs`)**

- `IntoResponse for Error` (behind domain's `axum` feature) only sets the status and parks the error; `render_errors` writes the localised body. Every router must sit under that layer.

