# Definition of done: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>".

- [ ] AC-DD-01 - A new failure is an `ErrorCode` in `domain/src/error.rs` with its text in `vi.toml` and `en.toml` `[errors]` - grep the code in both locales
- [ ] AC-DD-02 - Every new user-facing word is a key in both `vi.toml` and `en.toml` (same keys), Vietnamese only in the locale files - the convention tests pass
- [ ] AC-DD-03 - The vocabulary: nhà cung cấp, bà con, tin cần mướn, yêu cầu liên hệ, vật tư, nông sản, giá tại nơi sản xuất, rác (English: provider, farmers, hire request, contact request, farm supplies, farm produce, farm-gate price) - read the new keys
- [ ] AC-DD-04 - Every new route has a name in `web/src/routes.rs`; templates link with `url_for`, Rust with `routes::url` - grep for literal paths
- [ ] AC-DD-05 - Every new public route is in `features::RULES` or `ALWAYS_OPEN` - the features test passes
- [ ] AC-DD-06 - New permission keys are in `application/src/catalogue.rs` (grantable to the right roles); every state-changing use case and admin read starts with `actor.require(PERM_…)` - read the use cases
- [ ] AC-DD-07 - Owner-scoped queries match the owner in the same statement; the business comes from the session, never the request - read the repository calls
- [ ] AC-DD-08 - Handlers use `ApiJson` / `ApiPath` / `ApiQuery` / `ApiForm` / `ApiMultipart`; pages render through `views::render_page` / `render_admin` - read the handlers
- [ ] AC-DD-09 - Schema changes are a new migration (DDL only, append-only, never an edit of one that ran); the schema holds the rule (`add_reference`, `at_most_one`, `not_blank`, CHECK), with an `it/database.rs` case - read the migration
- [ ] AC-DD-10 - Repository queries use the Sea-ORM builder; `Expr::cust_with_values` only for PostGIS, with `$1`; every sort ends with `id` - read the queries
- [ ] AC-DD-11 - A list that can grow is paged (`?page=`, `listing::Pagination`, `pagination_nav`, list + count methods, `total_or_count`) - read the list
- [ ] AC-DD-12 - Demo data: the new kind is in `demo/data.json` (and `demo_volume.rs` if it grows with volume), flagged or owned by a demo business, removed by the seed removal - read the loader
- [ ] AC-DD-13 - Settings: a tunable value is a registry entry in `application::settings` read through `SettingsReader`, never a constant; security limits, retention and the privacy floor stay constants - read the new values
- [ ] AC-DD-14 - Templates sit at the right atomic level, use Bootstrap before custom CSS, have no `style=""` / `<style>`, Alpine attributes name registered members, field limits from `limits` - the convention tests pass
- [ ] AC-DD-15 - Business logic stays in use cases; pages and handlers only marshal - read the handlers
- [ ] AC-DD-16 - The matching nested `CLAUDE.md` (and `docs/api.md` for a JSON route) is updated with the new rule, route or setting - read the doc diff
- [ ] AC-DD-17 - An islands source change comes with the rebuilt, committed `static/js/islands.js` - the verify step
