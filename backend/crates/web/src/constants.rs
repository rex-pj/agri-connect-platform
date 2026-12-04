use std::num::NonZeroU32;

use application::constants::RADIUS_DEFAULT_M;

const fn per_minute(n: u32) -> NonZeroU32 {
    // A zero quota would block every request; fall back to 1/min so a typo
    // here throttles hard instead of failing to compile in a const context.
    match NonZeroU32::new(n) {
        Some(v) => v,
        None => NonZeroU32::MIN,
    }
}

// ── Rate limiting (per client IP, in-process) ─────────────────────────────────
pub(crate) const AUTH_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(10);
pub(crate) const PUBLIC_WRITE_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(30);
/// Call buttons (a card's number revealed, a tap counted): a budget of their
/// own, the size of the public writes', so calls never use up the forms'.
pub(crate) const CALL_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(30);
/// Searches (text and near-me, pages and JSON): each is a query over the
/// listings. Generous, because one carrier address is many farmers; it stops
/// a script, not a village.
pub(crate) const PUBLIC_SEARCH_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(240);
/// An IPv6 client is its /64: one subscriber holds the whole prefix, and a
/// budget per address would be no budget at all.
pub(crate) const RATE_LIMIT_IPV6_PREFIX_BITS: u32 = 64;
/// The IPv6 block (its /48) the phone cap counts its /64 visitors together
/// in (`PHONES_PER_BLOCK_PER_DAY`): the size a tunnel or a VPS hands out.
pub(crate) const PHONE_CAP_IPV6_BLOCK_BITS: u32 = 48;
/// The longest `x-request-id` a client may bring; a UUID is 36.
pub(crate) const REQUEST_ID_MAX_LEN: usize = 64;
/// How long a request may run before it is given up on (uploads excepted).
pub(crate) const REQUEST_TIMEOUT_SECS: u64 = 30;
/// Generous: an admin clearing a moderation queue clicks fast. It exists to
/// stop a stolen session or a runaway script, not a person.
pub(crate) const MEMBER_WRITE_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(120);

// ── Contact ───────────────────────────────────────────────────────────────────
/// A Zalo chat with a Vietnamese phone number is this followed by the number
/// (the `zalo` template filter): every provider is reachable there by phone.
pub(crate) const ZALO_CHAT_URL: &str = "https://zalo.me/";
/// A map at one point is this followed by `lat,lng`: the admin checks where
/// a provider was placed (its ward, the near-me page) against the map.
pub(crate) const MAP_POINT_URL: &str = "https://www.google.com/maps?q=";

// ── Database ──────────────────────────────────────────────────────────────────
/// Connections in the pool when `DB_MAX_CONNECTIONS` is unset. A page takes a
/// few at once (its lists side by side), so this is a handful of pages in
/// flight, not twenty.
pub(crate) const DB_MAX_CONNECTIONS: u32 = 20;
/// How long a request waits for a free connection before it fails, in
/// seconds: a full pool answers "try again" at once instead of queueing
/// every visitor behind the slow ones.
pub(crate) const DB_ACQUIRE_TIMEOUT_SECS: u64 = 5;
/// The longest one statement may run when `DB_STATEMENT_TIMEOUT_SECS` is
/// unset, in seconds. Under `REQUEST_TIMEOUT_SECS`: a query whose request
/// was given up on must not keep its connection busy. Migrations run on
/// their own connection without it.
pub(crate) const DB_STATEMENT_TIMEOUT_SECS: u64 = 20;

// ── Server ────────────────────────────────────────────────────────────────────
/// Used when BIND_ADDR is unset. 0.0.0.0 so the container port mapping works.
pub(crate) const DEFAULT_BIND_ADDR: &str = "0.0.0.0:5173";

/// Used when APP_URL is unset: Rust is the front door on :5173 in development.
pub(crate) const DEFAULT_APP_URL: &str = "http://localhost:5173";

// ── Uploads ───────────────────────────────────────────────────────────────────
/// Decoding is the expensive part of an upload; this budget is per client and
/// separate from other writes, so image uploads cannot starve form saves.
pub(crate) const UPLOAD_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(20);
/// Multipart boundaries and part headers on top of the file itself. Without
/// it, a file of exactly UPLOAD_MAX_BYTES is cut off by the body limit.
pub(crate) const MULTIPART_OVERHEAD_BYTES: usize = 64 * 1024;
/// The files the settings page's identity form may carry at once: the logo
/// and the browser icon.
pub(crate) const BRAND_FORM_FILES: usize = 2;
/// The most bytes one character takes in UTF-8: room for a text box of so
/// many characters in a body limit.
pub(crate) const MAX_UTF8_BYTES: usize = 4;
/// The multipart field the image arrives in.
pub(crate) const IMAGE_FIELD: &str = "image";
/// An id is never reused (a new image gets a new id), so a cached copy can
/// never go stale.
pub(crate) const FILE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
/// Used when no R2 or GCS bucket and no UPLOAD_DIR is set.
pub(crate) const DEFAULT_UPLOAD_DIR: &str = "./data/uploads";

// ── Home page ─────────────────────────────────────────────────────────────────
/// Featured products shown: one row on a wide screen, three on a phone.
pub(crate) const HOME_PRODUCT_COUNT: usize = 6;
/// Tiles in one home row of categories below 992 px (`.cat-strip`): the row
/// shown folded, its last place the "+N" toggle when more do not fit.
pub(crate) const HOME_TILES_PHONE: usize = 4;
/// The same from 992 px, where each errand takes half the page.
pub(crate) const HOME_TILES_WIDE: usize = 5;
/// How many crop prices the home page shows (each crop's newest).
pub(crate) const HOME_PRICES_SHOWN: usize = 4;
/// How many featured services the home page shows on a phone, where each
/// card takes most of the screen; the rest show from 768 px.
pub(crate) const HOME_SERVICES_ON_PHONE: usize = 3;
/// How many of the home page's prices a phone shows (the rest from 768 px,
/// where they sit in two columns).
pub(crate) const HOME_PRICES_ON_PHONE: usize = 3;
/// A price older than this many days is still on the board (its
/// commodity's freshness window decides that) but drawn faded, so a farmer
/// tells this week's price from an older one at a glance.
pub(crate) const PRICE_STALE_DAYS: i64 = 3;
/// From how many areas with a price the price page's area box takes typing
/// (Tom Select, loaded only then): a shorter list is quicker to pick from
/// plainly, and the farmer's phone is spared the library.
pub(crate) const PRICE_AREA_SEARCH_MIN: usize = 8;

// ── Admin dashboard ───────────────────────────────────────────────────────────
/// Areas of the demand report listed as nearest to steady (most weeks at
/// the bar first).
pub(crate) const DASHBOARD_NEAR_AREAS: usize = 5;

// ── Pages ─────────────────────────────────────────────────────────────────────
/// Search engines show about this much of a meta description.
pub(crate) const META_DESCRIPTION_MAX_CHARS: usize = 150;

// ── Search page ───────────────────────────────────────────────────────────────
/// Results of each kind shown on /search; "Xem thêm" leads to the full list.
pub(crate) const SEARCH_PREVIEW_COUNT: usize = 6;

// ── Near-me page ──────────────────────────────────────────────────────────────
/// The radius choices on /explore, in metres. Each is inside the use case's
/// 100 m – 50 km bounds.
pub(crate) const EXPLORE_RADII_M: [i64; 4] = [5_000, 10_000, 25_000, 50_000];
/// The use case's default (the onboarding promises "trong 10 km"), as a
/// whole number of metres for the radius links. Must be one of the choices.
pub(crate) const EXPLORE_DEFAULT_RADIUS_M: i64 = RADIUS_DEFAULT_M as i64;
const _: () = assert!(EXPLORE_RADII_M[1] == EXPLORE_DEFAULT_RADIUS_M);

/// Metres in a kilometre: radii are kept in metres, shown in whole km.
pub use application::constants::METRES_PER_KM;

/// A distance in metres as whole kilometres, as the pages show it.
pub const fn km(metres: i64) -> i64 {
    metres / METRES_PER_KM
}

// ── Server ────────────────────────────────────────────────────────────────────
/// The SMTP port when `SMTP_PORT` is unset (submission with STARTTLS).
pub(crate) const SMTP_PORT_DEFAULT: u16 = 587;
/// How often expired refresh tokens are deleted, in seconds.
pub(crate) const SESSION_PURGE_EVERY_SECS: u64 = 3_600;
/// How often taps and searches older than `EVENT_KEEP_WEEKS` are counted
/// into the weekly totals and deleted, and job posts older than
/// `JOB_POST_KEEP_DAYS` deleted, in seconds. A day is soon enough, and the
/// first run is at startup.
pub(crate) const EVENT_ROLL_UP_EVERY_SECS: u64 = 86_400;
/// How often the rate limiters forget idle clients, and the repeat filters
/// the taps and searches past their window, in seconds.
pub(crate) const RATE_LIMIT_PRUNE_EVERY_SECS: u64 = 300;
/// How long the `healthcheck` command waits for the server, in seconds.
pub(crate) const HEALTHCHECK_TIMEOUT_SECS: u64 = 5;

/// The Zalo Graph endpoint that converts a Mini App's location or phone
/// token (with the app's secret key) into the data it stands for.
pub(crate) const ZALO_GRAPH_URL: &str = "https://graph.zalo.me/v2.0/me/info";
/// How long that call may take, in seconds, before the farmer is told to
/// try again (a token expires two minutes after it was issued).
pub(crate) const ZALO_TIMEOUT_SECS: u64 = 10;

// ── The map a provider places its business on ─────────────────────────────────
/// The tile host when `MAP_TILE_URL` is unset: OpenStreetMap's own, free
/// for light use with attribution (its tile usage policy). A busier site
/// sets a paid host of the same `{z}/{x}/{y}` form.
pub(crate) const MAP_TILE_URL_DEFAULT: &str = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
/// How this server names itself to the tile host (its User-Agent, with the
/// version and `APP_URL`).
pub(crate) const MAP_TILE_CLIENT: &str = "agri-connect";
/// Where the map's credit line leads: OpenStreetMap's copyright page, as its
/// licence asks of every map drawn from its data.
pub(crate) const MAP_ATTRIBUTION_URL: &str = "https://www.openstreetmap.org/copyright";
/// How long one tile may take, in seconds.
pub(crate) const MAP_TILE_TIMEOUT_SECS: u64 = 10;
/// How long a browser (and Cloudflare) keeps a tile: a week, as the tile
/// host's own answers say.
pub(crate) const MAP_TILE_CACHE_SECS: u64 = 7 * 24 * 60 * 60;
/// Tiles per client a minute: one view of the map is about twenty, and a
/// provider pans and zooms. It stops a script copying the map, not a person.
pub(crate) const MAP_TILE_RATE_LIMIT_PER_MIN: NonZeroU32 = per_minute(600);

// ── `agri-connect demo-data` (the demo data at volume) ────────────────────────
/// Providers generated when `--providers` is not given: the size the
/// platform is tried and timed at (about 5 000 rows of each kind).
pub(crate) const DEMO_VOLUME_PROVIDERS_DEFAULT: u32 = 5_000;
/// The most `--providers` takes: everything is written in one transaction.
pub(crate) const DEMO_VOLUME_PROVIDERS_MAX: u32 = 50_000;
/// The seed when `--seed` is not given: the same rows on every machine.
pub(crate) const DEMO_VOLUME_SEED_DEFAULT: u64 = 2_026;

// ── Colour box (`molecules/form_field.html` `color_select`) ───────────────────
/// The swatches a category's colour box suggests: the platform's own greens
/// and amber, then the darker tones the demo catalogue uses, each dark enough
/// for white text on it (WCAG AA). Any other colour may still be picked.
pub(crate) const COLOR_PRESETS: &[&str] = &[
    "#065f46", "#047857", "#14532d", "#92400e", "#a16207", "#9a3412", "#7c2d12", "#7f1d1d",
    "#1e3a8a", "#1e40af", "#155e75", "#6d28d9",
];
/// What the colour box shows before a colour is chosen (a colour box always
/// holds one): the platform's green.
pub(crate) const COLOR_DEFAULT: &str = "#065f46";

/// The longest text an admin list's word filter keeps (the providers'
/// address filter, `ListPosition::area`), the box's `maxlength` too.
pub(crate) const ADMIN_TEXT_FILTER_MAX: usize = 60;
