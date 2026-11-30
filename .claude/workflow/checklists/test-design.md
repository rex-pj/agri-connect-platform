# Test design: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>".

## Access and ownership
- [ ] AC-TD-01 - Another owner's record (service, supply, inquiry, review, job) answers `service_not_found` / `product_not_found` / … and changes nothing - a TC with a second provider's id
- [ ] AC-TD-02 - Each permission the change uses is refused without it (`it/authz.rs` style), and a role that may not be granted the key cannot get it (`permission_not_for_role`) - TCs per key
- [ ] AC-TD-03 - A signed-in visitor's taps and searches are not stored; an anonymous one's are - TCs for both

## Features and settings
- [ ] AC-TD-04 - The feature gate: on, preview (only `feature.preview`, `noindex`, the strip), off (`route_not_found`, every link to it hidden: `it/features.rs`) - one TC per stage
- [ ] AC-TD-05 - A value read from a setting is tested at its default and at a changed value, and the use case reads it per use (no copy kept) - TCs changing the setting mid-test
- [ ] AC-TD-06 - Writes while the feature is off answer `feature_off` - a TC per write

## Limits and races
- [ ] AC-TD-07 - Caps (`listings.*`, `jobs.*`, per-client windows): at the cap, one past, and parallel requests (`it/races.rs`) - TCs for each
- [ ] AC-TD-08 - Paged lists: `?page=` past the end lands on the last page; public lists stop at `PUBLIC_MAX_PAGE`, admin at `ADMIN_MAX_PAGE`; a full page triggers the count - TCs at the edges

## Data
- [ ] AC-TD-09 - Every new schema rule has a refused-row case in `it/database.rs` (`the_schema_refuses_rows_that_contradict_each_other`) - the case list
- [ ] AC-TD-10 - Demo data: a new kind of row is loaded and removed by `/setup/seed`, carries or follows `is_demo`, and never reaches a real partner's report or a real business (`it/demo_data.rs`) - TCs load, remove, isolation
- [ ] AC-TD-11 - A row placed in a ward calls `load_admin_units`; its `ward_code` is written with its position - a TC reading `ward_code` back
- [ ] AC-TD-12 - Hidden parents hide children: a hidden sector, commodity, type, area preset or provider takes its records off public pages and the board - a TC per parent

## Search and text
- [ ] AC-TD-13 - Search finds a thing with and without accents and under each synonym (`SYNONYMS`: heo / lợn, bắp / ngô); shorter than `SEARCH_QUERY_MIN` is `search_too_short` - TCs for each
- [ ] AC-TD-14 - The sector: a page with the switch follows the cookie; home, `/explore` and `/search` ignore it; `sector=` with words narrows only that search; a chosen category is never narrowed - TCs per page touched

## Time and privacy
- [ ] AC-TD-15 - Days and weeks are Vietnam's (`VN_UTC_OFFSET_SECS`, Monday to Sunday): a TC just before and just after midnight in Vietnam - the TC list
- [ ] AC-TD-16 - Demand figures: a figure above zero and under `DEMAND_REPORT_MIN_COUNT` is hidden, a total that would reveal it is hidden too (`at_least`), on the page, CSV, JSON and a partner's view alike - TCs on each view
- [ ] AC-TD-17 - A partner sees only its grants (area × categories per contract), never one contract's areas with another's categories - a TC with two contracts

## Pages
- [ ] AC-TD-18 - A page form: success is 303 with a flash (PRG); a refusal re-renders with the error's status, the typed values and one message per field - TCs for both
- [ ] AC-TD-19 - The page renders in vi and en (the `lang` cookie) with no raw key; links come from route names (an unknown one fails the render) - a TC per language
- [ ] AC-TD-20 - SEO: a public content page has its title and meta from the data; `/account`, `/provider/**`, `/admin/**` and the auth pages are `noindex` - a TC per page
- [ ] AC-TD-21 - An admin hide / turn off / delete takes an optional reason, is audited (`Change::…`), and shows in the record's history - a TC reading the audit row
