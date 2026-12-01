# Code: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>". The written rules are the nested `CLAUDE.md` files.

## Architecture
- [ ] AC-CQ-01 - The "DDD / Layer Integrity Rules" of `backend/CLAUDE.md` hold in every file, not only recent ones: use cases import only domain, ports and repository traits; Sea-ORM, `jsonwebtoken`, `bcrypt` only in infrastructure; handlers and pages hold no business rule - `it/conventions.rs` covers part; grep the rest
- [ ] AC-CQ-02 - Each "the one definition" the docs name is the only implementation of its rule (`live_public`, `ward_code_at`, `notice_email`, `supply_in_sector`, `category_in_sector`, `OFFERS_THE_JOB`, `aggregate`, `build_board`, `list_sector`, `sha256_hex`, `display_name`, `mask_email`) - grep for the same condition elsewhere
- [ ] AC-CQ-03 - Templates sit at the right atomic level (atoms compose nothing but `atoms/icon.html`, molecules only atoms, organisms atoms and molecules, pages the rest) - read each template's includes and imports

## Leftovers (each a candidate for a convention test)
- [ ] AC-CQ-04 - Locale keys in `vi.toml` / `en.toml` that no template `t(key=…)` and no Rust `text(…)` / `text_with(…)` / `Worded` / error code uses - list the keys, grep each (dynamic keys such as `role.<code>`, `permission.<key>`, `audit.<code>`, `features.<code>` are built at run time: check their families, not each key)
- [ ] AC-CQ-05 - Templates under `templates/` never rendered (`render_page`, `render_admin`, `views::render`) nor included, imported or extended; macros never called - grep each file and macro name
- [ ] AC-CQ-06 - Files under `static/` (CSS, JS, images, fonts, `static/img/forms/`) nothing links (templates, `app.css` `url(…)`, `app.js`) - grep each file name; vendored libraries are listed in `static/vendor/VERSIONS`
- [ ] AC-CQ-07 - Route names in `web/src/routes.rs` (`ROUTES`) nothing links (`url_for(name=…)`, `routes::url(…)`) and no router mounts - grep each name
- [ ] AC-CQ-08 - `ErrorCode` variants never constructed; their `[errors]` texts - grep each variant
- [ ] AC-CQ-09 - Permission keys in `application/src/catalogue.rs` no `actor.require` checks; settings in `application::settings` nothing reads - grep each key
- [ ] AC-CQ-10 - Alpine components registered in `static/js/app.js` no template names (`x-data="…"`), and template `x-data` names `app.js` does not register - compare the two lists
- [ ] AC-CQ-11 - CSS classes in `static/css/app.css` no template or script uses - grep each class
- [ ] AC-CQ-12 - Demo data words (`infrastructure/src/demo/vocabulary.json`) and `data.json` entries nothing loads - read the loader
- [ ] AC-CQ-13 - Docs: every file, function, route, constant and setting the `CLAUDE.md` files and `docs/api.md` name still exists - grep each backticked name
