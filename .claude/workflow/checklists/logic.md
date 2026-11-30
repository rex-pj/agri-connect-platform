# Logic: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>". The rules are in the nested `CLAUDE.md` files, above all `backend/crates/application/CLAUDE.md`.

## State machines to tabulate
- [ ] AC-LG-01 - Inquiry `new → contacted → closed`, any → `spam`, reopen; `answered_on` set the first time it becomes `contacted` or `closed`, never again - read `admin_usecase.rs`, `provider_dashboard_usecase.rs`, `pages::status_steps`
- [ ] AC-LG-02 - Job post `open / closed / spam`; shown to providers only while open and at most `jobs.open_days` old (`OFFERS_THE_JOB`); purged after `JOB_POST_KEEP_DAYS` whatever its status - read the job repository
- [ ] AC-LG-03 - Article `draft / published / hidden`; `published_on` set once and kept - read `PostUseCase`
- [ ] AC-LG-04 - Review hidden → shown by an admin; the reply removed by a blank answer - read `ReviewUseCase`
- [ ] AC-LG-05 - Partner contract in force between its dates (both included, Vietnam days) while its partner is on; a partner off stops its contracts - read `PartnerUseCase`
- [ ] AC-LG-06 - Information page version in force: the latest whose `effective_on` has come; a page on / preview / off by its own stage - read `InfoPageUseCase`

## Boundaries and time
- [ ] AC-LG-07 - Every "today", day and week uses `VN_UTC_OFFSET_SECS`; report weeks Monday to Sunday; `DEMAND_WEEKS` whole weeks before this one - grep `Utc::now`, `Local`, `date_naive`
- [ ] AC-LG-08 - Price freshness: a price shows within its commodity's `price_fresh_days`; the move compares with the price before within `PRICE_HISTORY_DAYS`; prices not after today, at most `PRICE_PER_UNIT_MAX` - read `PriceUseCase::build_board`
- [ ] AC-LG-09 - `EVENT_KEEP_WEEKS` roll-up: rows older are counted into the week tables and deleted; no read of a tap or search older than that; the report's totals are the same before and after a roll-up - T / query
- [ ] AC-LG-10 - Caps: `listings.services_per_business` / `products_per_business` (hidden ones count, the business row locked), `jobs.open_per_phone` within `jobs.open_days`, never past the `*_MAX` constants - T: `it/races.rs`

## Consistency
- [ ] AC-LG-11 - One definition of a lead (call and Zalo taps, inquiries without spam): the dashboard's weekly table, the demand report (page, CSV, JSON), a partner's report and an area's line (`area_progress`, the report's sum row) agree on the same data - T: compare them on the demo data
- [ ] AC-LG-12 - Demand suppression (`aggregate`): no hidden figure can be recovered from the shown ones and the totals; `at_least` is the shown parts plus one - a property test over random grids
- [ ] AC-LG-13 - Public visibility (`live_public`): a service shows only when shown, not deleted, its category shown and its business live; hiding a commodity takes its crops off the board; the same rule on pages and the JSON API - T
- [ ] AC-LG-14 - The sector rule (`listing::list_sector`): pages and JSON alike; a chosen category or typed search never narrowed - T
- [ ] AC-LG-15 - Demo scope (`DemoScope`): the admin's report counts demo data while loaded and says so; a real partner's never; a demo partner's only demo; a demo job post reaches only a demo business - T: `it/demo_data.rs`

## Data invariants (read-only queries on the demo data at volume)
- [ ] AC-LG-16 - `businesses.ward_code` equals the ward of its position (`ward_code_at`) for every business with a position - query
- [ ] AC-LG-17 - Every review's inquiry belongs to the business reviewed and was answered (`contacted` / `closed`); one review per phone hash and business - query
- [ ] AC-LG-18 - Every sponsored shop lies in its contract's area (the province, or the ward); every contract's ward is in its province - query
- [ ] AC-LG-19 - No business lists more services or supplies than its cap; no phone has more open job posts within the window than `jobs.open_per_phone` - query
- [ ] AC-LG-20 - No tap or search row older than `EVENT_KEEP_WEEKS`; no job post older than `JOB_POST_KEEP_DAYS` (after the daily task has run) - query
- [ ] AC-LG-21 - `answered_on` set exactly for the inquiries that were ever `contacted` or `closed` (none on a `new` one never answered) - query
