# Review: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>".

- [ ] AC-RV-01 - The "DDD / Layer Integrity Rules" of `backend/CLAUDE.md` hold: `UserRole` only from the domain; use cases import only domain, ports and repository traits; no `jsonwebtoken`, `bcrypt` or Sea-ORM outside infrastructure - read the imports
- [ ] AC-RV-02 - Access is never decided by comparing role names; a use case taking an `Actor` checks a permission first - read the use cases
- [ ] AC-RV-03 - Middleware only finds the caller; handlers call `require_actor` and pass `&actor` on - read the handlers
- [ ] AC-RV-04 - Side effects (emails, audit, cleanup) subscribe to domain events; use cases do not call them - read the use case
- [ ] AC-RV-05 - "One definition" rules are called, not rewritten: `live_service` / `live_product` / `live_public`, `ward_code_at`, `notice_email`, `supply_in_sector` / `category_in_sector`, `OFFERS_THE_JOB`, `aggregate`, `build_board`, `list_sector` - grep the diff for the same condition
- [ ] AC-RV-06 - The database counts, Rust never does: no window of rows loaded to count or pick from - read the queries
- [ ] AC-RV-07 - What is derived from a position (`ward_code`) is written in the same statement as the position - read the writes
- [ ] AC-RV-08 - No server-side cache added - read the diff
- [ ] AC-RV-09 - Text search across two tables is two subqueries, each over one table's folded index - read the search
- [ ] AC-RV-10 - Admin pages follow the admin rules: one toolbar (`admin_search`, `ListPosition` passed whole), row actions in order, confirm + reason for hide / delete, record pages with `RecordHeader`, edit sheets for short records - compare with a sibling page
- [ ] AC-RV-11 - The farmer's phone at 360 px comes first: large targets, minimal text, works without JS (links and plain forms first) - read the template
- [ ] AC-RV-12 - Colours follow the rules: green only for shown / active / verified / call, hidden rows grey, amber buttons with `--a800` text - read the classes
- [ ] AC-RV-13 - Internal logs are English and hold no phone, email or token - grep the new `tracing` lines
