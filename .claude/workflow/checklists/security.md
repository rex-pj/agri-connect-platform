# Security: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>". The rules are in `backend/CLAUDE.md` "Security Model".

## Evidence at the last check (2026-11-28; re-check each audit)
- No `Command::new`, no `unsafe` in `backend/crates`; no XML crate of our own, but `quick-xml` 0.38 comes in through `object_store` (parses only the storage provider's answers; `cargo tree -i quick-xml`); `reqwest` only in `infrastructure/src/map_tiles.rs` and `zalo_gateway.rs`; no `#[serde(deny_unknown_fields)]` anywhere; `local_path` in `web/src/pages/language.rs` checks `back=`; `private, no-cache` set in `views.rs`, `features.rs`, `admin/demand.rs`.

## Items
- [ ] AC-SEC-01 - Every route × {anonymous, provider, partner, admin without the permission} answers as `catalogue.rs` and the route tables say - T: `it/authz.rs`; the full route matrix test when added
- [ ] AC-SEC-02 - Owner routes (`/provider/*`, `/api/provider/*`) given another business's id answer `*_not_found` and change nothing - T: `it/own_services.rs`, `it/supplies.rs`, `it/inbox.rs`, `it/reviews.rs`
- [ ] AC-SEC-03 - Markdown (`MarkdownRenderer`, `infrastructure/src/markdown_renderer.rs`): typed HTML becomes text; links only `https`, `http`, `mailto`, `tel`, this site, `#`; images only `/files/…`; the one output not escaped - T: payloads through an article and an info page
- [ ] AC-SEC-04 - Every `back=` / return path (`/language`, `/sector`, admin `back=list`, `ListPosition`) goes through one local-path check, rebuilt from numbers, never a posted URL - G: grep `back`; T: `//evil.example`, `https://…`, `/\evil`
- [ ] AC-SEC-05 - Every signed-in page answers `Cache-Control: private` (Cloudflare is in front) - T
- [ ] AC-SEC-06 - Origin check: a non-GET with a foreign Origin is `cross_origin_request`; a `CORS_ORIGINS` origin only without a session cookie (the Zalo Mini App's shared host) - T: `it/router_errors.rs` / `it/zalo.rs`
- [ ] AC-SEC-07 - Sessions: `__Host-` names behind TLS, refresh rotation and family revocation on reuse, `sid` checked on every request, `sessions_valid_after` after a password change - T: `it/sessions.rs`
- [ ] AC-SEC-08 - Lockout per client (an IPv6 /64) and per account; a wrong password always `invalid_credentials` after the same bcrypt work; unknown emails against the decoy hash - T: `it/lockout.rs`
- [ ] AC-SEC-09 - Reset and email change: single-use, hashed, `PASSWORD_RESET_LINKS_MAX`, background email so known and unknown answer alike; the new address's account never revealed - T: `it/account_changes.rs`
- [ ] AC-SEC-10 - Per-client caps: sign-ups (`SIGNUP_ATTEMPTS_PER_CLIENT`), contact requests per client and provider, job posts per client and per phone; atomic under parallel requests - T: `it/races.rs`
- [ ] AC-SEC-11 - Leads cannot be inflated: one visitor's taps within `CALL_REPEAT_SECS` are one; signed-in taps and searches never stored - T: `it/call_clicks.rs`
- [ ] AC-SEC-12 - Reviews only from the phone of an answered contact request, once per phone and provider, hidden until shown, the same answer whether stored or not; suspect signs shown to the moderator - T: `it/reviews.rs`
- [ ] AC-SEC-13 - Demand report privacy: figures under `DEMAND_REPORT_MIN_COUNT` hidden, a total revealing one hidden too, on page, CSV, JSON and a partner's view; a partner sees only its grants, never a mix of two contracts - T: `it/demand.rs`, `it/partners.rs`
- [ ] AC-SEC-14 - Personal data: a farmer's phone and name reach only the provider contacted (inbox, job posts nearby) and admins; never a partner, never a public page; job posts never public - G / T
- [ ] AC-SEC-15 - Uploads: `ImageProcessor` sniffs, caps pixels before decoding, re-encodes JPEG / PNG, strips EXIF; no SVG; `/files/{id}` takes only a UUID - T: `it/media.rs`
- [ ] AC-SEC-16 - CSV exports escape formula cells (`csv_field`) - T
- [ ] AC-SEC-17 - Zalo: `ZALO_APP_SECRET` only on the server (`ZaloGraphGateway`); a phone read from Zalo is never treated as verified - G
- [ ] AC-SEC-18 - Startup refuses in production: no admin and no `SETUP_TOKEN`, no `SMTP_HOST`, a `JWT_SECRET` under 32 bytes, demo data at volume - G: `web/src/startup.rs`
- [ ] AC-SEC-19 - Database roles: the app runs as `agri_app` (rows only), migrations as `agri_owner` - T: `it/database.rs` `the_app_role_cannot_change_the_schema`
- [ ] AC-SEC-20 - Infrastructure: the VM accepts web traffic only from Cloudflare; Cloudflare SSL "Full (strict)" with the Origin Certificate; backups encrypted in Cloud Storage with a tested restore; the GCP project is shared, so service accounts hold only this app's roles - G: `deploy/`, and ask the user what the console shows
- [ ] AC-SEC-21 - Privacy law (Vietnam's Personal Data Protection Law, in force 2026-01-01): consents per version (`consents`), retention (`EVENT_KEEP_WEEKS`, `JOB_POST_KEEP_DAYS`) enforced daily, an account can be deleted with its consents - G / T
- [ ] AC-SEC-22 - CI: actions pinned to SHAs; `audit.yml` runs on every change and weekly; each ignore in `backend/.cargo/audit.toml` has its reason - G
