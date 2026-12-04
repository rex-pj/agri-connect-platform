//! HTTP request shapes. Field rules live in the use cases, not here, so the
//! JSON API and the server-rendered forms enforce exactly the same ones.

use application::inputs::{ReviewInput, ServiceInput, UpdateProfileInput};
use domain::models::admin_list::{state_in, AdminFilter, AdminSort};
use serde::Deserialize;

// ── Auth ──────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub(crate) struct LoginRequest {
    /// The account's email.
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub(crate) struct CreateAdminRequest {
    pub email: String,
    pub password: String,
    pub full_name: Option<String>,
    /// SETUP_TOKEN, when the server has one.
    pub setup_token: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub full_name: Option<String>,
    pub business_name: String,
    pub business_phone: String,
    /// The terms and personal data policy were accepted (asked while they
    /// are on).
    #[serde(default)]
    pub accepted_terms: bool,
}

#[derive(Deserialize)]
pub(crate) struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub(crate) struct UpdateMeRequest {
    pub full_name: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ChangeEmailRequest {
    pub new_email: String,
    pub current_password: String,
}

#[derive(Deserialize)]
pub(crate) struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Deserialize)]
pub(crate) struct ResetPasswordRequest {
    pub new_password: String,
}

// ── Admin ─────────────────────────────────────────────────────────────────────

/// GET /api/admin/prices: a page, maybe of one crop's prices.
#[derive(Deserialize)]
pub(crate) struct AdminPricesQuery {
    pub page: Option<i64>,
    pub crop_id: Option<i32>,
}

/// A paged list with no filter: `page?` (1 when absent).
#[derive(Deserialize)]
pub(crate) struct PageQuery {
    pub page: Option<i64>,
}

#[derive(Deserialize)]
pub(crate) struct AssignUserRequest {
    /// The account's email: an existing account of the role is linked, else
    /// one is created with `password`.
    pub email: String,
    #[serde(default)]
    pub password: String,
}

/// An admin's correction of an account (`PUT /api/admin/users/{id}`).
#[derive(Deserialize)]
pub(crate) struct UpdateUserRequest {
    pub full_name: Option<String>,
    /// Another address moves the account there once the link is opened.
    pub email: Option<String>,
    pub reason: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UpdateUserRoleRequest {
    pub role_code: String,
}

#[derive(Deserialize)]
pub(crate) struct ToggleActiveRequest {
    pub is_active: bool,
    pub reason: Option<String>,
}

/// Optional JSON body for DELETE endpoints that support an audit reason.
#[derive(Deserialize, Default)]
pub(crate) struct DeleteWithReasonBody {
    pub reason: Option<String>,
}

/// Optional JSON body for verification toggle (PATCH with no other payload).
#[derive(Deserialize, Default)]
pub(crate) struct SetVerificationRequest {
    pub is_verified: bool,
    pub reason: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct CreateCategoryRequest {
    pub name: String,
    pub slug: String,
    pub category_type: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub display_order: i16,
    /// A sector's code (`/api/admin/sectors`); absent or empty: every sector.
    #[serde(default)]
    pub sector: String,
}

/// `text`: the category form's name or slug as typed; `id`: the category being
/// edited, absent on create.
#[derive(Deserialize)]
pub(crate) struct SlugSuggestionQuery {
    #[serde(default)]
    pub text: String,
    pub id: Option<i32>,
}

/// `q`: what an icon box holds as typed.
#[derive(Deserialize)]
pub(crate) struct IconSearchQuery {
    #[serde(default)]
    pub q: String,
}

#[derive(Deserialize)]
pub(crate) struct UpdateCategoryRequest {
    pub name: String,
    pub slug: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub display_order: i16,
    /// Absent or empty: every sector (a PUT replaces it like the rest).
    #[serde(default)]
    pub sector: String,
}

#[derive(Deserialize)]
pub(crate) struct UpdateInquiryStatusRequest {
    pub status: String,
    pub reason: Option<String>,
}

/// POST /api/admin/locations and PUT /api/admin/locations/{id}.
#[derive(Deserialize)]
pub(crate) struct LocationRequest {
    #[serde(default)]
    pub label: String,
    /// Left out with a `ward`: the ward's point.
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub display_order: i32,
    /// `w28471`: fills a blank label and a missing point from that ward.
    pub ward: Option<String>,
}

impl From<LocationRequest> for application::inputs::LocationInput {
    fn from(r: LocationRequest) -> Self {
        Self {
            label: r.label,
            lat: r.lat.unwrap_or(f64::NAN),
            lng: r.lng.unwrap_or(f64::NAN),
            display_order: r.display_order,
            ward: r.ward,
        }
    }
}

/// POST /api/admin/locations/bulk: a preset for each ward (`w28439`).
#[derive(Deserialize)]
pub(crate) struct LocationsFromWardsRequest {
    pub wards: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct ToggleVisibleRequest {
    pub is_visible: bool,
    pub reason: Option<String>,
}

// ── Provider dashboard ────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub(crate) struct UpdateProfileRequest {
    pub name: String,
    pub phone: String,
    pub description: Option<String>,
    pub address: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    /// The ward chosen from the list (`w28439`): without a point, or with
    /// one elsewhere, the business is placed at its centre.
    #[serde(default)]
    pub ward: Option<String>,
}

impl From<UpdateProfileRequest> for UpdateProfileInput {
    fn from(r: UpdateProfileRequest) -> Self {
        Self {
            name: r.name,
            phone: r.phone,
            description: r.description,
            address: r.address,
            lat: r.lat,
            lng: r.lng,
            ward: r.ward,
        }
    }
}

/// GET /api/provider/reviews is a list; PUT /api/provider/reviews/{id}/reply
/// sets the answer (blank or absent: no answer).
#[derive(Deserialize)]
pub(crate) struct ReviewReplyRequest {
    #[serde(default)]
    pub reply: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct CreateProductRequest {
    pub category_id: i32,
    /// The commodity it is for; missing: every one.
    #[serde(default)]
    pub commodity_id: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub price: Option<i64>,
    pub unit: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UpdateProductRequest {
    pub category_id: i32,
    /// The commodity it is for; missing: every one.
    #[serde(default)]
    pub commodity_id: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub price: Option<i64>,
    pub unit: Option<String>,
}

/// POST and PUT /api/provider/services: one of the caller's own services.
#[derive(Deserialize)]
pub(crate) struct OwnServiceRequest {
    pub category_id: i32,
    /// Missing or blank takes the category's name.
    #[serde(default)]
    pub name: String,
    pub description: Option<String>,
    pub price_note: Option<String>,
}

impl OwnServiceRequest {
    pub(crate) fn into_input(self) -> ServiceInput {
        ServiceInput {
            category_id: self.category_id,
            name: self.name,
            description: self.description,
            price_note: self.price_note,
        }
    }
}

// ── Admin products & services ─────────────────────────────────────────────────

/// The query of every admin JSON list: a page, narrowed to one provider
/// (where the list has one), by `name` (what the matching page's search box
/// searches), to one `status` (the list's own: `INQUIRY_STATUSES`,
/// `JOB_STATUSES`, `admin_list::*_LIST_STATES`), ordered by `sort`
/// (`newest`, `oldest`, `name`; absent: the list's own order).
#[derive(Deserialize)]
pub(crate) struct AdminListQuery {
    pub page: Option<i64>,
    pub provider_id: Option<i32>,
    pub name: Option<String>,
    pub status: Option<String>,
    pub sort: Option<String>,
}

impl AdminListQuery {
    /// The criteria, `status` already checked (`None`: every one).
    pub fn filter(&self, state: Option<&'static str>) -> AdminFilter {
        AdminFilter {
            provider_id: self.provider_id,
            category_id: None,
            location_id: None,
            rating: None,
            unanswered: false,
            kind: None,
            role_id: None,
            gap: None,
            area: None,
            contract: None,
            today: None,
            sector: None,
            created_from: None,
            created_to: None,
            search: self.name.clone(),
            state,
            sort: self.sort.as_deref().and_then(AdminSort::parse),
        }
    }

    /// The criteria of a list whose statuses are `states`; any other
    /// status is every one.
    pub(crate) fn filter_in(&self, states: &[&'static str]) -> AdminFilter {
        let state = self.status.as_deref().and_then(|s| state_in(states, s));
        self.filter(state)
    }
}

#[derive(Deserialize)]
pub(crate) struct AdminCreateServiceRequest {
    pub business_id: i32,
    pub category_id: i32,
    pub name: String,
    pub description: Option<String>,
    pub price_note: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AdminUpdateServiceRequest {
    pub category_id: i32,
    pub name: String,
    pub description: Option<String>,
    pub price_note: Option<String>,
}

/// A supply an admin lists for a provider (`business_id`).
#[derive(Deserialize)]
pub(crate) struct AdminCreateProductRequest {
    pub business_id: i32,
    #[serde(flatten)]
    pub product: AdminUpdateProductRequest,
}

#[derive(Deserialize)]
pub(crate) struct AdminUpdateProductRequest {
    pub category_id: i32,
    /// The commodity it is for; missing: every one.
    #[serde(default)]
    pub commodity_id: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub price: Option<i64>,
    pub unit: Option<String>,
}

// ── Products ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub(crate) struct ProductBrowseQuery {
    pub category_id: Option<i32>,
    /// The supplies for this commodity, and those for every one.
    pub commodity_id: Option<i32>,
    pub name: Option<String>,
    pub min_price: Option<i64>,
    pub max_price: Option<i64>,
    /// Accepted values: "newest" (default) | "price_asc" | "price_desc"
    pub sort: Option<String>,
    pub page: Option<i64>,
}

// ── Explore ───────────────────────────────────────────────────────────────────

/// Combined query for GET /api/explore/providers and /api/explore/services.
/// When `lat` and `lng` are present the handler runs a geo-search;
/// otherwise it runs a paginated browse.
#[derive(Deserialize)]
pub(crate) struct ProvidersQuery {
    // ── geo-search fields ──────────────────────────────────────────────────
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub radius: Option<f64>,
    // ── shared ────────────────────────────────────────────────────────────
    /// A service *category* id: providers offering a live service in it, or
    /// the services in it.
    /// `category_id` is the clear name; `service_id` is kept for existing
    /// clients (it is not a `services.id`, unlike the inquiry's).
    #[serde(alias = "category_id")]
    pub service_id: Option<i32>,
    // ── browse fields ─────────────────────────────────────────────────────
    pub name: Option<String>,
    /// A shown sector's code (`/api/explore/sectors`): its categories and those of
    /// every sector, unless a category or a text is given (as the pages).
    pub sector: Option<String>,
    /// Accepted values: "verified_first" (default) | "newest" | "name_asc"
    pub sort: Option<String>,
    pub page: Option<i64>,
}

/// `?sector=`: the featured data and the alerts of one sector (and of
/// every sector); none or blank for all.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct SectorQuery {
    pub sector: String,
}

#[derive(Deserialize)]
pub(crate) struct CategoriesQuery {
    #[serde(rename = "type")]
    pub cat_type: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct InquiryRequest {
    pub business_id: i32,
    pub topic: String,
    pub requester_name: String,
    pub requester_phone: String,
    pub note: Option<String>,
    pub service_id: Option<i32>,
    /// The supply the request is about, when it is about one.
    #[serde(default)]
    pub product_id: Option<i32>,
}

/// POST /api/explore/reviews: a farmer's review of a provider they reached
/// through the platform, from the phone their contact request came from.
#[derive(Deserialize)]
pub(crate) struct ReviewRequest {
    pub business_id: i32,
    pub reviewer_name: String,
    pub reviewer_phone: String,
    pub rating: Option<i16>,
    pub comment: Option<String>,
}

impl From<ReviewRequest> for ReviewInput {
    fn from(r: ReviewRequest) -> Self {
        Self {
            business_id: r.business_id,
            reviewer_name: r.reviewer_name,
            reviewer_phone: r.reviewer_phone,
            rating: r.rating,
            comment: r.comment,
        }
    }
}

/// POST /api/explore/calls: a tap on a public call button (sent by the
/// `callBeacon` Alpine component).
#[derive(Deserialize)]
pub(crate) struct CallRequest {
    pub kind: String,
    pub id: i32,
    /// `call` (the default) or `zalo`.
    #[serde(default)]
    pub channel: Option<String>,
}

/// GET /api/explore/phone: the number a list card's call button reveals
/// (sent by the `phoneReveal` Alpine component), by the same target as a
/// call: `kind` (`service`, `product`, `provider`) and that record's id.
#[derive(Deserialize)]
pub(crate) struct RevealQuery {
    pub kind: String,
    pub id: i32,
}

/// `?area=` of the demand report: a province (`p82`), a ward (`w28439`),
/// `none` (businesses with no ward), or empty for every area.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct DemandQuery {
    pub area: String,
}

impl DemandQuery {
    /// The area in focus; anything unknown is all of them.
    pub fn focus(&self) -> Option<application::admin_units::AreaKey> {
        application::admin_units::AreaKey::parse(&self.area)
    }
}

/// POST /api/admin/partners and PUT /api/admin/partners/{id}.
#[derive(Deserialize)]
pub(crate) struct PartnerRequest {
    pub name: String,
    pub kind: String,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}

impl From<PartnerRequest> for application::inputs::PartnerInput {
    fn from(r: PartnerRequest) -> Self {
        Self {
            name: r.name,
            kind: r.kind,
            contact_name: r.contact_name,
            phone: r.phone,
            email: r.email,
        }
    }
}

/// POST /api/admin/partners/{id}/contracts. Dates are `YYYY-MM-DD`; a date
/// that does not parse is reported by the use case like a missing one.
#[derive(Deserialize)]
pub(crate) struct ContractRequest {
    /// `p82` (a whole province) or `w28439` (one ward); ignored on an edit.
    pub area: Option<String>,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub monthly_fee: Option<i64>,
    pub note: Option<String>,
    #[serde(default)]
    pub category_ids: Vec<i32>,
}

impl From<ContractRequest> for application::inputs::ContractInput {
    fn from(r: ContractRequest) -> Self {
        let date = |s: Option<String>| {
            s.and_then(|s| chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
        };
        Self {
            area: r.area,
            starts_on: date(r.starts_on),
            ends_on: date(r.ends_on),
            monthly_fee: r.monthly_fee,
            note: r.note,
            category_ids: r.category_ids,
        }
    }
}

/// POST /api/admin/partners/{id}/contracts/{cid}/sponsored.
#[derive(Deserialize)]
pub(crate) struct SponsorRequest {
    pub business_id: i32,
}

/// GET /api/explore/prices: one area, or every area.
#[derive(Deserialize)]
pub(crate) struct PriceBoardQuery {
    pub location_id: Option<i32>,
    /// A shown sector's code (`/api/explore/sectors`): its commodities only.
    pub sector: Option<String>,
}

/// POST /api/admin/sectors or /api/admin/alert-kinds, PUT of one.
#[derive(Deserialize)]
pub(crate) struct CodedRequest {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub display_order: i16,
}

impl From<CodedRequest> for application::inputs::CodedInput {
    fn from(r: CodedRequest) -> Self {
        Self {
            name: r.name,
            icon: r.icon,
            display_order: r.display_order,
        }
    }
}

/// POST /api/admin/commodities, PUT /api/admin/commodities/{id}.
#[derive(Deserialize)]
pub(crate) struct CommodityRequest {
    pub name: String,
    /// A sector's code (`/api/admin/sectors`).
    pub sector: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub display_order: i16,
    /// Days a price of its crops stays on the board (default 14).
    #[serde(default = "default_price_fresh_days")]
    pub price_fresh_days: i16,
}

impl From<CommodityRequest> for application::inputs::CommodityInput {
    fn from(r: CommodityRequest) -> Self {
        Self {
            name: r.name,
            sector: r.sector,
            icon: r.icon,
            display_order: r.display_order,
            price_fresh_days: r.price_fresh_days,
        }
    }
}

/// POST /api/admin/crops, PUT /api/admin/crops/{id}.
#[derive(Deserialize)]
pub(crate) struct CropRequest {
    pub name: String,
    /// The commodity it is of.
    pub commodity_id: Option<i32>,
    pub unit: String,
    #[serde(default)]
    pub display_order: i32,
}

impl From<CropRequest> for application::inputs::CropInput {
    fn from(r: CropRequest) -> Self {
        Self {
            name: r.name,
            commodity_id: r.commodity_id,
            unit: r.unit,
            display_order: r.display_order,
        }
    }
}

/// POST /api/admin/prices. The day is `YYYY-MM-DD`; one that does not parse
/// is refused like a missing one. No `price_high`: one price (high = low).
#[derive(Deserialize)]
pub(crate) struct PriceRequest {
    pub crop_id: Option<i32>,
    pub location_id: Option<i32>,
    pub observed_on: Option<String>,
    pub price_low: Option<i64>,
    pub price_high: Option<i64>,
    pub note: Option<String>,
}

impl From<PriceRequest> for application::inputs::PriceInput {
    fn from(r: PriceRequest) -> Self {
        Self {
            crop_id: r.crop_id,
            location_id: r.location_id,
            observed_on: r
                .observed_on
                .and_then(|s| chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()),
            price_low: r.price_low,
            price_high: r.price_high.or(r.price_low),
            note: r.note,
        }
    }
}

/// POST /api/explore/jobs. Where: `lat`/`lng` (the phone's position) or a
/// `location_id` preset.
#[derive(Deserialize)]
pub(crate) struct JobRequest {
    pub category_id: Option<i32>,
    pub location_id: Option<i32>,
    /// A ward (`w28439`): its centre, when no `lat`/`lng` is given.
    #[serde(default)]
    pub ward: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub requester_name: String,
    #[serde(default)]
    pub requester_phone: String,
}

impl JobRequest {
    /// The use case's input, posted by `client` (`client_key`).
    pub(crate) fn into_input(self, client: String) -> application::inputs::JobInput {
        application::inputs::JobInput {
            category_id: self.category_id,
            location_id: self.location_id,
            ward: self.ward,
            lat: self.lat,
            lng: self.lng,
            description: self.description,
            requester_name: self.requester_name,
            requester_phone: self.requester_phone,
            client,
        }
    }
}

/// PATCH /api/admin/jobs/{id}/status.
#[derive(Deserialize)]
pub(crate) struct JobStatusRequest {
    pub status: String,
    pub reason: Option<String>,
}

/// POST /api/zalo/location and /api/zalo/phone: the user's Zalo access token
/// (`getAccessToken`) and the Mini App's one-time token.
#[derive(Deserialize)]
pub(crate) struct ZaloTokenRequest {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub token: String,
}

fn default_price_fresh_days() -> i16 {
    application::constants::PRICE_FRESH_DAYS_DEFAULT
}

/// GET /api/places/ward: the point a pin was dropped on.
#[derive(Deserialize)]
pub(crate) struct PlaceQuery {
    pub lat: f64,
    pub lng: f64,
}

/// GET /api/places/wards: the words typed in a ward box.
#[derive(Deserialize)]
pub(crate) struct WardSearchQuery {
    #[serde(default)]
    pub q: String,
}
