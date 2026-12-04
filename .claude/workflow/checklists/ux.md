# Ux: Agri-Connect

Project-only items, scored with the plugin's base and stack items. One item per line: "- [ ] <item> - <how to check>".

The primary user is a farmer on a low-end Android phone on a weak signal: check at 360 px first, then 1280 px.

## Level A
- [ ] AC-UX-A-01 - Markup checks run in `it/ux_markup.rs` (labels, `alt`, no `href="#"` actions, title / meta / `noindex`, vi and en, HTML budget); `it/conventions.rs` covers inline styles, `| safe`, words outside the locale files, Alpine members - both modules pass
- [ ] AC-UX-A-02 - Field limits and patterns come from `limits` (`maxlength`, `minlength`, `limits.phone_pattern`), placeholders are locale text - read the template

## Level B
- [ ] AC-UX-B-01 - The page works on the app frame at 360 px: top bar, bottom tabs, sheets as bottom sheets; from 768 px sheets are centred dialogs - screenshots at 360 and 1280
- [ ] AC-UX-B-02 - Forms without JS: a sheet is a card on the page, a confirmation an anchored form, the location box falls back to the ward list - check the plain markup

## Level C
- [ ] AC-UX-C-01 - Words: nhà cung cấp, bà con, tin cần mướn, yêu cầu liên hệ, vật tư, nông sản, giá tại nơi sản xuất, rác; a farmer hires ("Thuê làm"), buys ("Mua vật tư"), sells (the price board), and the two directions never share a word - read the visible text
- [ ] AC-UX-C-02 - Bootstrap 5 components and utilities first; custom CSS only in `static/css/app.css`; FontAwesome `fa-solid` icons - read the template and CSS diff
- [ ] AC-UX-C-03 - Colours: green only for shown / active / verified / call; a hidden or off row grey (`table-light text-body-secondary`), never amber; amber buttons with `--a800` text; price moves ▲ / ▼ in the text colour, never green / red - read the classes and screenshot
- [ ] AC-UX-C-04 - Call buttons are `molecules/call_button.html`: on a listing's page `call_button` with the phone number as label, plus the Zalo button; on a list card `card_call` ("Gọi", no number in the HTML, revealed on a tap) - read the template, view the list's source
- [ ] AC-UX-C-05 - Admin pages: one toolbar (`admin_search`), row actions in order (show / hide, delete, edit, open), confirm + reason for hide / delete, short records edited in a sheet, record pages in three layers (header, strip, content) - compare with a sibling admin page
- [ ] AC-UX-C-06 - The language switch is in its one place (top bar right end; under the card on auth pages), never repeated - screenshot
- [ ] AC-UX-C-07 - Templates sit at the right atomic level and reuse the existing atoms, molecules and organisms - read the includes
