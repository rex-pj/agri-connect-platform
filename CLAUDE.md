# Agri-Connect Platform

## Project Vision

An aggregator platform for the Southern Vietnam agricultural ecosystem, solving information fragmentation between farmers and service/supply providers. Core values: **Local · Transparent · Timely**.

Target region: Mekong Delta (priority: durian farms around Cai Lậy, Đồng Tháp; rice fields in An Giang). Places use the units in force since 1 July 2025: 34 provinces, wards and communes, no districts (Tiền Giang is now part of Đồng Tháp, Kiên Giang of An Giang, Long An of Tây Ninh).

---

## Repository Structure

```
agri-connect-platform/
├── backend/                    # Cargo workspace; layering enforced by crate boundaries
│   ├── crates/
│   │   ├── domain/             # Models, repository traits, the one Error type (no I/O)
│   │   ├── application/        # Use cases, ports, inputs/outputs, validation, catalogue
│   │   ├── infrastructure/     # Sea-ORM entities + repos, JWT, bcrypt, SMTP, storage, seeders
│   │   ├── web/                # Axum: pages, handlers, middleware, routing, extractors, startup
│   │   │   ├── src/pages/      # Server-rendered pages (one module per page or area)
│   │   │   ├── templates/      # Tera: atoms/ molecules/ organisms/ pages/ layouts/
│   │   │   ├── static/         # CSS, fonts, Bootstrap, Alpine, the committed islands.js
│   │   │   └── locales/       # vi.toml, en.toml: every user-facing word ([errors] by code, [text] by key)
│   │   └── tests/              # Integration + convention tests (no workspace lints): one binary, tests/it/ (a module per file in main.rs)
│   ├── islands/                # Svelte custom elements → static/js/islands.js
│   └── migration/              # Sea-ORM migrations: DDL only, append-only
├── deploy/                     # compose, Caddy, VM deploy script, backups (see deploy/README.md)
└── zalo-mini-app/              # Zalo Mini App (React, zmp-ui, zmp-sdk): a JSON API client (see its README)
```

---

## Tech Stack

### Backend

- **Language:** Rust (edition 2021; toolchain pinned in `backend/rust-toolchain.toml`)
- **Framework:** Axum 0.8, with tower-http (CORS, security headers, request ids, tracing)
- **Async runtime:** Tokio
- **ORM:** Sea-ORM 1.1 with PostgreSQL; migrations with sea-orm-migration
- **Database:** PostgreSQL with PostGIS extension for geo queries
- **Auth:** JWT (jsonwebtoken 9) + bcrypt 0.15
- **Rate limiting:** governor 0.6
- **Email:** Lettre 0.11 (SMTP)
- **Uploads:** image 0.25 (re-encoding), object_store 0.12 (Cloudflare R2, Cloud Storage or local disk)
- **HTTP client:** reqwest 0.12 (the Zalo Graph API only)
- **Serialization:** Serde + serde_json; toml for the locale files
- **Validation:** our own rules (`application/src/validation.rs`, collected with `domain::Validation`); no validation crate
- **Logging:** tracing + tracing-subscriber
- **Error handling:** one hand-written `domain::Error` (an `ErrorCode` each); thiserror 2 only for startup errors (`web/src/startup.rs`)
- **IDs:** integer keys; UUID v4 only for uploaded files
- **Config:** environment variables read in `web/src/startup.rs`, `.env` through dotenvy; no config crate
- **Versions:** every third-party version and kept feature is in `backend/Cargo.toml` `[workspace.dependencies]`, the one place to change them

### Infrastructure

- **Cloud:** Google Compute Engine (one VM, docker compose), Artifact Registry, Cloud Storage for backups; Cloudflare in front (proxy, Origin Certificate) and R2 for uploads; deployed by GitHub Actions
- **Map tiles:** OpenStreetMap's tile server (`MAP_TILE_URL` for another host), fetched by the server (`MapTiles` port, `OsmMapTiles`), only the tiles touching Vietnam (`MAP_REGION_*`, zoom `MAP_ZOOM_MIN`–`MAP_ZOOM_MAX`), kept a week by the browser and Cloudflare, never on the server
- **Integration:** Zalo Mini App (`zalo-mini-app/`: near me, prices, job post over the JSON API; position and phone tokens read with `ZALO_APP_SECRET`); Zalo OA (planned)

---

## Architecture

### Backend Layers

The backend follows a strict layered architecture. Dependencies flow inward only.

```
HTTP Request
    ↓
pages/ handlers/       — parse & validate HTTP input, call use case, render or return JSON
    ↓
application/usecases/  — orchestrate domain logic, call repository traits
    ↓
domain/repositories/   — trait definitions (interfaces)
    ↑
infrastructure/repositories/  — Sea-ORM implementations injected at startup
```

- **Pages and handlers** hold no business logic — only HTTP marshalling. Pages render HTML; handlers serve the JSON API. Both call the same use cases.
- **Use cases** hold all business logic — they never touch Sea-ORM or HTTP types directly.
- **Repository traits** define what persistence operations exist; the infrastructure layer implements them.
- **`AppState`** wires every use case at startup and is injected into every handler via Axum's `State` extractor.

---

## Where the rest lives

Claude Code loads a folder's CLAUDE.md when it works on a file there; read the one that covers a task before starting it.

| File | Holds |
| --- | --- |
| `backend/CLAUDE.md` | Domain model and geo pattern, security model, backend-wide rules, DDD / layer integrity rules |
| `backend/crates/application/CLAUDE.md` | The business rules, feature by feature (services, reviews, demand, partners, catalogue, prices, sectors, info pages, articles, alerts, settings, features, jobs, Zalo) |
| `backend/crates/infrastructure/CLAUDE.md` | Scale rules, migrations, platform data vs demo data |
| `backend/crates/web/CLAUDE.md` | Frontend stack and components, atomic design, page route map, URL names, page rules, SEO |
| `docs/api.md` | Every JSON API endpoint |
| `.claude/workflow/` | The dev-workflow profile and project checklists |

---

## Product Roadmap

### Phase 1 — MVP

- [ ] Provider directory with service tags (mud dredging, machine repair, fertilizer, drone spraying, etc.)
- [x] Geo-search: filter providers within configurable radius
- [x] Provider profile: real photos, capabilities, phone number
- [x] Click-to-call: direct connection, no middleman
- [x] Zalo chat button on detail pages, counted as a lead like a call
- [x] Contact/inquiry form → stored in DB with status tracking
- [x] Admin panel: users, providers, categories, inquiries, reviews
- [x] Field onboarding: an admin lists a provider from its phone number (no account needed), edits its profile, assigns an account later
- [x] Weekly leads (calls, Zalo, inquiries) on the admin dashboard: the go / no-go figure for an area
- [x] Provider self-service dashboard: profile + product management
- [x] Auth: JWT login, registration, password reset, account lockout

### Phase 2 — Trust & Growth

Grow the rest only once one area sustains real leads week after week (the admin dashboard's weekly table). An area is a location preset ("Cai Lậy, Đồng Tháp") and the radius around it, not an administrative unit: there are no districts since July 2025.

- [x] Review system: only from a phone whose contact request the provider answered (`contacted` / `closed`: `INQUIRY_STATUSES_REVIEWABLE`, linked by `reviews.inquiry_id`), one per phone and provider (`reviewer_phone_hash`, SHA-256), hidden until an admin shows it, with the provider's public reply (`ReviewUseCase`)
- [ ] Verification badges ("blue tick") for vetted providers
- [x] Demand posts: farmers post a job, the providers nearby that offer it are emailed and see it on their jobs page

### Phase 3 — Ecosystem & Monetization (B2B)

- [x] Demand report: category × province / ward × week (calls, Zalo, inquiries, searches, unmet searches), aggregates only, small figures hidden; the admin's page, CSV and JSON, and each partner's view of its own areas and categories
- [x] Partners: brand, dealer, cooperative or exporter; contracts by area × categories × dates × monthly fee; a `partner` account that reads only its report; paying partners and revenue by area
- [x] Administrative units: 34 provinces and 3 321 wards with official codes, points and boundaries; the demand report and partner contracts by province and ward
- [x] Sponsored placement: a contract's providers of its area shown first on that area's near-me page, labelled "Tài trợ", moved up, never hiding the others, counted like any lead
- [x] Compliance directory: export-compliance service categories (growing-area codes, residue testing, traceability), sponsored like any other
- [x] Crop price feed: the admin enters the day's farm-gate price of a crop per area; `/prices` and the home page show the fresh ones
- [x] Zalo Mini App: services near the farmer with a call button, crop prices, a job post; the position and phone come from Zalo (`zalo-mini-app/`)

---

## Monetization Model

Farmers and small providers (an excavator owner, a mechanic, a spraying crew) use the platform for free: they are individual households that will not pay a monthly fee, and a listing that costs money empties the directory. The revenue comes from the companies behind them, who have marketing budgets and need what only the platform has, real local demand and a way to the right farmer at the right moment:

1. **Demand data (B2B):** fertilizer and crop-protection brands, machinery dealers, cooperatives pay for the demand report of their categories and areas. Aggregates only: a partner never sees a farmer's name or phone, nor a count small enough to point at one household (cells under a minimum are hidden).
2. **Sponsored placement (B2B):** a drone or machinery dealer pays to put the providers it sells to or trains first in its categories and areas (they need customers to pay off their machines); labelled, never exclusive.
3. **Compliance and export partners (B2B):** cooperatives and durian exporters sponsor the directory of export-compliance services their growers must use.
4. **Optional, later:** a provider's own paid boost, only once providers ask for more reach than the free listing gives.

The weekly leads table is the sales argument: "last week in Cai Lậy, X farmers looked for spraying". No partner is signed before one area sustains real leads.

---

## Go-To-Market Strategy

1. **Field trip:** 1 week on-the-ground in target area to collect 50–100 initial provider listings manually
2. **Launch:** Minimal PWA + hyper-targeted Facebook Ads by area radius to drive first users
3. **Iterate:** Refine UI/UX based on farmer feedback (less text, more images, large buttons)
4. **First partners:** with 8+ weeks of steady leads in one area, take the demand figures to 2–3 local dealers (drone, fertilizer, machinery) and one cooperative; a first sponsored category per area
5. **Scale:** Expand to adjacent areas using oil-spill growth model, each area opened with its own field trip and partners

---

## KPIs

- New provider registrations per month
- Leads per week (call taps + Zalo taps + inquiries, spam left out; admin dashboard)
- Areas with steady leads (8+ weeks in a row): the markets partners can be sold
- Paying partners, and revenue per area
- Click-to-call conversion rate
- User retention rate (return visits for crop prices / weather)

---

## Development Guidelines

### General

- No hardcoding: all configuration (URLs, limits, secrets, feature flags) must come from environment variables or constants files. Never inline values that could vary between environments.
- No fake data, no stub implementations: every function must do real work. No `todo!()`, `unimplemented!()`, placeholder returns, or `// TODO: implement` stubs left in committed code.
- No code duplication: extract shared logic into helpers, utilities, or shared modules. If you write the same expression or pattern twice, factor it out.
- Functions that can be used interchangeably must be used consistently across the codebase — do not reimplement logic that already exists elsewhere.

---

## Running Locally

```powershell
cd backend
# Copy .env.example to .env; needs DATABASE_URL (PostgreSQL + PostGIS) and a 32-byte JWT_SECRET
cargo run --bin agri-connect
# Browse http://localhost:5173: the Rust server serves every page and the API.

# Before every push: both must pass across the whole workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# Database tests (each copies its own database from a template kept until the migrations change, and drops it):
# TEST_DATABASE_URL=postgres://... cargo test --workspace -- --include-ignored
# One file's tests: cargo test -p integration-tests --test it search_page:: -- --include-ignored

# Demo data at volume (about 5 000 rows of each kind; development only):
DEMO_ACCOUNT_PASSWORD=... cargo run --bin agri-connect -- demo-data [--providers 5000] [--seed 2026]
# Remove it from /setup/seed like the small demo set.

# Only after changing backend/islands/src: rebuild and commit the bundle
cd islands; npm ci; npm run build

# The Zalo Mini App (see zalo-mini-app/README.md)
cd ../../zalo-mini-app; npm ci; npm run build
```

> **Windows note:** If `npm` fails with a script execution policy error, run:
> `Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser`

### Deployment

GitHub Actions (`.github/workflows/ci.yml`, `deploy.yml`) builds one image and deploys it to one Compute Engine VM; one-time setup, backups and the restore procedure are in `deploy/README.md`.
