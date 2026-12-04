# Agri-Connect API

## API Endpoints

All routes are assembled in `backend/crates/web/src/routings/app_routing.rs`. Every error body is `{ code, message, field_errors? }`; `code` is the stable machine identifier.

### Public (no auth)

**Providers' phones:** no public JSON answer carries one (`phone`, `business_phone`, `vendor_phone` are null) except `/api/explore/services` with a position, the Zalo Mini App's near-me list, whose `business_phone` is given within the visitor's daily cap (`PHONES_PER_VISITOR_PER_DAY` distinct businesses) and null past it.

| Method | Path | Description |
| --- | --- | --- |
| GET | `/health/live`, `/health/ready` | Liveness; readiness (database reachable) |
| GET | `/api/explore/providers` | Geo-search (`lat`, `lng`, `radius?` default 10 km, `category_id?`) or browse (paginated, `page?`) |
| GET | `/api/explore/providers/{id}` | Provider detail |
| GET | `/api/explore/services` | Same two modes as providers, over public services (`name?` = text, `sort?`, `sector?`); each with its business |
| GET | `/api/explore/services/{id}` | Public service detail |
| GET | `/api/explore/featured` | Home featured data: services (one per verified provider), providers, products (`sector?`) |
| GET | `/api/explore/alerts` | Alerts in force today (`sector?`: that sector's and every sector's), newest first, as the home page |
| GET | `/api/explore/features` | Which parts the caller sees, `{prices, near_me, supplies, directory, reviews, jobs}` (a part in preview only for `feature.preview`): the Zalo Mini App offers only those |
| GET | `/api/explore/categories` | Category listing (filter by `type=service\|product`) |
| GET | `/api/explore/locations` | Location presets listing |
| GET | `/api/explore/sectors` | The shown sectors, in their order: what every `sector=` filter takes |
| GET | `/api/explore/alert-kinds` | The shown alert kinds, in their order |
| GET | `/api/explore/commodities` | The shown commodities (cây trồng, vật nuôi), by sector and order: what `commodity_id` filters take |
| POST | `/api/explore/jobs` | A job post (`category_id`, `lat`+`lng`, else `ward` `w28439` (its centre), else `location_id`; description, name, phone; 201 `{id}`; 30/min) |
| POST | `/api/zalo/location`, `/api/zalo/phone` | The Zalo Mini App's `{access_token, token}` → `{lat, lng}` / `{phone}` through the Zalo Graph API (`ZALO_APP_SECRET`; unset: 503 `zalo_not_configured`; 30/min) |
| GET | `/api/explore/prices` | Farm prices by commodity (`commodities`, each crop's `commodity_id`): each shown crop's latest price per area within its commodity's `price_fresh_days`, its move (`location_id?`, `sector?`) |
| GET | `/api/explore/prices/latest` | The few newest prices the website's home strip shows (each crop's newest fresh one, most recent first, `HOME_PRICES_SHOWN`) with the board's `today` (`location_id?`, `sector?`): the Zalo Mini App's home, which picks nothing itself |
| GET | `/api/explore/products` | Browse products (paginated, `category_id?`, `commodity_id?`) |
| GET | `/api/explore/products/{id}` | Product detail |
| POST | `/api/explore/contact` | Submit contact/inquiry (`service_id?` or `product_id?`: what it is about; rate-limited: 30/min) |
| GET | `/api/explore/providers/{id}/reviews` | Shown reviews: `count`, `average`, the newest `PUBLIC_REVIEWS_SHOWN` with the provider's replies |
| POST | `/api/explore/reviews` | A review (`business_id`, name, phone, `rating` 1–5, comment; 201, hidden until approved; 30/min) |
| POST | `/reviews` | Same review as a page form (urlencoded); 303 + flash, or the page re-shown with the sheet open |
| GET | `/api/explore/phone` | The number a list card's call button reveals (`?kind=service\|product\|provider&id=`): `{phone, display}`, both null past the visitor's daily phone cap (the same count as a listing's own page and the near-me list); not a lead; `private, no-store`; 30/min; a hidden or unknown record as for the call log |
| POST | `/api/explore/calls` | A tap on a public call or Zalo button (`{kind, id, channel?}`: `call` default, `zalo`; 204; 30/min); the business is looked up from the record |
| POST | `/contact` | Same inquiry as a page form (urlencoded); 303 + one-time flash, or the page re-shown with field errors |
| GET | `/files/{id}`, `/files/{id}/thumb` | Uploaded image (JPEG, cached forever; ids are never reused) |
| GET | `/api/places/wards` | The active wards whose name or province holds every word of `q` (accents ignored, at least `SEARCH_QUERY_MIN` characters), by name, at most `WARD_SEARCH_RESULTS`: `{wards: [{value, label}]}`; a ward box that loads as it is typed (searches budget) |
| GET | `/api/places/ward` | The ward a point lies in (`lat`, `lng`): `{area, label, approximate}` (`w28439`, "Xã Bình Phú, Đồng Tháp"; `area` empty outside every ward); the location box's pin (searches budget) |
| GET | `/map/tiles/{z}/{x}/{y}` | A map tile of the region, PNG, a week in cache (`map_tile_not_found` outside it, `map_unavailable` when the host fails; 600/min) |

### Auth (rate-limited: 10 req/min)

| Method | Path | Description |
| --- | --- | --- |
| POST | `/api/auth/tokens` | Login → JWT (in a session of its own): `{email, password}` |
| DELETE | `/api/auth/tokens` | Logout: the caller's token stops working at once (204) |
| POST | `/api/users` | Provider self-registration |
| POST | `/api/auth/password-resets` | Send password reset email |
| PATCH | `/api/auth/password-resets/{token}` | Consume reset token, set new password |
| POST | `/api/admin/setup` | Create first admin account (rate-limited, one-time) |

### User (session required)

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/users/me` | Current user profile |
| PATCH | `/api/users/me` | The name the account is shown by (`full_name`, blank clears it; 204) |
| PATCH | `/api/users/me/password` | Change password |
| POST | `/api/users/me/email` | Move to `new_email` (`current_password`; 202: nothing changes until the link sent there is opened) |
| DELETE | `/api/users/me/sessions` | Every session of the account ends (204) |

### Admin (each route checks its own permission key, e.g. `user.read`, `provider.verify`)

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/admin/stats` | Dashboard statistics (with `previous_calls`, the `CALL_STATS_DAYS` before, and `new_businesses`, real ones of the last `NEW_BUSINESS_DAYS`) |
| GET | `/api/admin/reports/demand` | Demand report (`area?`: `p82`, `w28439`, `none`; each area's `value`, `level`, `label`, `weeks`, `weeks_at_bar`; hidden figures are `value: null`; `report.demand.read`) |
| GET | `/api/admin/partners` | Partners, a page (`page?`), with contracts in force and monthly revenue (`partner.manage`) |
| POST | `/api/admin/partners` | Create a partner (201 + detail) |
| GET | `/api/admin/partners/kpis` | Paying partners, monthly revenue, by province (`provinces`, the most first, each with its contract `areas`) |
| GET | `/api/admin/partners/{id}` | Partner detail with contracts |
| PUT | `/api/admin/partners/{id}` | Update a partner |
| PATCH | `/api/admin/partners/{id}/status` | Turn on / off (`is_active`, `reason?`; off: its contracts stop) |
| POST | `/api/admin/partners/{id}/account` | Link or create its report account (role `partner`) |
| POST | `/api/admin/partners/{id}/contracts` | Add a contract (`area`: `p82` / `w28439`, `category_ids`, `starts_on`, `ends_on`, `monthly_fee`, `note?`) |
| PUT / DELETE | `/api/admin/partners/{id}/contracts/{cid}` | Edit a contract (dates, fee, note, categories; not its area) / delete it (`reason?`) |
| POST / DELETE | `/api/admin/partners/{id}/contracts/{cid}/sponsored[/{bid}]` | Sponsor a shop of the area of the contract / stop (`reason?`, audited) |
| GET | `/api/admin/users` | User list (paginated) |
| GET | `/api/admin/users/{id}` | User detail |
| PATCH | `/api/admin/users/{id}/role` | Update user role |
| PATCH | `/api/admin/users/{id}/status` | Toggle user active state |
| PUT | `/api/admin/users/{id}` | Correct its name and email (`full_name?`, `email?`: another address waits for its link, 202; `reason?`; `user.update`, never one's own) |
| POST | `/api/admin/users/{id}/password-resets` | A reset link to its address (`reason?`; 204; `user.update`) |
| GET | `/api/admin/users/{id}/permissions` | Effective permissions (via role) |
| GET | `/api/admin/roles` | Role listing |
| GET | `/api/admin/roles/{id}` | Role detail |
| GET | `/api/admin/permissions` | All available permissions |
| GET | `/api/admin/categories` | Category listing |
| POST | `/api/admin/categories` | Create category |
| GET | `/api/admin/categories/{id}` | Category detail |
| PUT | `/api/admin/categories/{id}` | Update category |
| GET | `/api/admin/categories/slug` | Free slug for `text` (name or slug; `id?` = the one edited): `{slug, taken}` |
| GET | `/api/admin/icons` | Font Awesome names matching `q` (`fa-` and dashes optional), best first, at most `ICON_SEARCH_RESULTS`: `{icons}` (`category.manage` or `alert.manage`) |
| PATCH | `/api/admin/categories/{id}/status` | Toggle category active state |
| GET | `/api/admin/providers` | Provider list (paginated) |
| POST | `/api/admin/providers` | Create a provider with no account (profile boxes; 201 + detail; `provider.manage`) |
| GET | `/api/admin/providers/{id}` | Provider detail |
| PUT | `/api/admin/providers/{id}` | Replace its profile (the owner's rules; detail; `provider.manage`) |
| PATCH | `/api/admin/providers/{id}/verification` | Set verification badge (`is_verified`, `reason?`) |
| PATCH | `/api/admin/providers/{id}/status` | Turn a provider on / off (`is_active`, `reason?`; off: gone from public pages) |
| POST | `/api/admin/providers/{id}/users` | Link a provider account (or create one); one business per account |
| GET | `/api/admin/inquiries` | Inquiry list (paginated, `provider_id?`, `status?`); `requester_name` and `requester_phone` are null once cleared after `INQUIRY_KEEP_DAYS` |
| PATCH | `/api/admin/inquiries/{id}/status` | Update inquiry status (`status`, `reason?`); its `requester_name` / `requester_phone` null once cleared |
| GET | `/api/admin/reviews` | Review list (paginated, `provider_id?`) |
| PATCH | `/api/admin/reviews/{id}/visibility` | Toggle review visibility |
| GET | `/api/admin/jobs` | Job posts, newest first (`page?`, `status?`; `job.moderate`) |
| GET / PATCH | `/api/admin/settings` | Every setting by group (value, default, bounds, `changed_on`) / change some (`{values: {key: text}, reason?}`; 204; each broken value a field error on its key; `unknown_setting`) (`setting.manage`) |
| PATCH | `/api/admin/jobs/{id}/status` | `open` / `closed` / `spam` (`reason?`) |
| GET / POST, GET / PUT, PATCH | `/api/admin/alert-kinds`, `…/{id}`, `…/{id}/status` | Alert kinds, as the sectors (`alert.manage`) |
| GET / POST | `/api/admin/sectors` | Sectors (hidden too) / add one (`name`, `icon?`, `display_order?`; the code from the name; 201) (`category.manage`) |
| GET / PUT | `/api/admin/sectors/{id}` | Sector detail / edit (name, icon, order; the code stays) |
| PATCH | `/api/admin/sectors/{id}/status` | Show / hide a sector (`is_active`, `reason?`) |
| GET / POST | `/api/admin/commodities` | Commodities (hidden too) / add one (`name`, `sector`, `icon?`, `display_order?`; 201) (`category.manage`) |
| GET / PUT | `/api/admin/commodities/{id}` | Commodity detail / edit |
| PATCH | `/api/admin/commodities/{id}/status` | Show / hide a commodity (`is_active`, `reason?`) |
| GET / POST | `/api/admin/crops` | Crops (hidden too) / add one (201) (`price.manage`) |
| GET / PUT | `/api/admin/crops/{id}` | Crop detail / edit |
| PATCH | `/api/admin/crops/{id}/status` | Show / hide a crop (`is_active`, `reason?`) |
| GET / POST | `/api/admin/prices` | Prices entered, newest day first (`page?`) / enter one (`crop_id`, `location_id`, `observed_on`, `price_low`, `price_high?`, `note?`; 201 `{id}`) |
| DELETE | `/api/admin/prices/{id}` | Delete a price (`reason?`) |
| GET | `/api/admin/locations` | Location preset list |
| POST | `/api/admin/locations` | Create location preset (`ward?` `w28471` fills a blank label and a missing lat/lng) |
| POST | `/api/admin/locations/bulk` | A preset for each ward (`{wards: ["w28439", …]}`, at most `LOCATION_BULK_MAX`), named and placed as the one-ward form does; a name already there is passed over; one unknown ward refuses them all (201 `{created, skipped}`) |
| GET | `/api/admin/locations/{id}` | Location preset detail |
| PUT | `/api/admin/locations/{id}` | Update location preset |
| PATCH | `/api/admin/locations/{id}/status` | Toggle location active state |
| DELETE | `/api/admin/locations/{id}` | Delete location preset |
| GET | `/api/admin/products` | Product list (paginated) |
| POST | `/api/admin/products` | List a supply for a provider (`business_id` + the product boxes; the owner's rules and cap; 201 + detail) |
| GET | `/api/admin/products/{id}` | Product detail |
| PATCH | `/api/admin/products/{id}/active` | Toggle product active state |
| DELETE | `/api/admin/products/{id}` | Delete product |
| GET | `/api/admin/services` | Service list (paginated) |
| POST | `/api/admin/services` | Create service |
| GET | `/api/admin/services/{id}` | Service detail |
| PUT | `/api/admin/services/{id}` | Update service |
| PATCH | `/api/admin/services/{id}/active` | Toggle service active state |
| DELETE | `/api/admin/services/{id}` | Delete service |

### Provider Dashboard (`own.*` permissions; reads need only a session, except the inquiry inbox: `own.inquiry.manage`)

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/provider/profile` | View own business profile |
| PUT | `/api/provider/profile` | Update own business profile (`ward?` `w28439`: without a point, or with one in another ward, placed at its centre) |
| GET | `/api/provider/products` | List own products |
| POST | `/api/provider/products` | Create product |
| PUT | `/api/provider/products/{id}` | Update product |
| DELETE | `/api/provider/products/{id}` | Delete product |
| PUT | `/api/provider/products/{id}/image` | Replace product image (multipart field `image`; 20/min) |
| GET | `/api/provider/services` | List own services (admin-hidden ones too) |
| POST | `/api/provider/services` | Create service (blank name → category name; max 20) |
| PUT | `/api/provider/services/{id}` | Update service (never changes admin visibility) |
| DELETE | `/api/provider/services/{id}` | Delete service |
| PUT | `/api/provider/services/{id}/image` | Replace service image (multipart field `image`; 20/min) |
| GET | `/api/provider/reviews` | A page of the own business's reviews (waiting ones too; `page?`) |
| GET | `/api/provider/jobs` | A page of the open job posts near the own business (`page?`; `own.job.read`) |
| PUT | `/api/provider/reviews/{id}/reply` | Public answer (`{reply}`; blank removes it; 204; `own.review.reply`) |

### Partner (`partner.report.read`)

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/partner/report` | The partner account's own demand report (`area?`), its contracts in force |

### Setup (first-run / development only)

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/setup/status` | Check whether first admin exists |
| POST | `/api/setup/seed` | Load demo data (flagged is_demo) |
| DELETE | `/api/setup/seed` | Remove all demo data |

