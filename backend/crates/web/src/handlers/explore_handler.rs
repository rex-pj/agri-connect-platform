use application::{
    catalogue::PERM_FEATURE_PREVIEW,
    constants::RADIUS_DEFAULT_M,
    inputs::{
        list_sector, BrowseParams, CallInput, ContactInput, GeoSearchParams, SearchInput,
        SearchPlace, Visitor,
    },
    outputs::{BrowseResponse, BusinessSearchDto, PublicServiceDto, ServiceBrowseResponse},
    usecases::explore_usecase::ExploreUseCase,
};
use axum::{
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use domain::{models::business::ProviderSort, Error};
use serde::Serialize;

use crate::{
    app_state::AppState,
    extract::{ApiJson, ApiPath, ApiQuery},
    middleware::{
        auth::Viewer,
        client_ip::{client_key, visitor, ClientIp},
        phones::Phones,
    },
    requests::{
        CallRequest, CategoriesQuery, InquiryRequest, ProvidersQuery, RevealQuery, ReviewRequest,
        SectorQuery,
    },
    views::format_phone,
};

/// `/api/explore/providers` answers in two shapes depending on whether a
/// location was given; clients tell them apart by the top-level JSON type.
#[derive(Serialize)]
#[serde(untagged)]
enum ProvidersResponse {
    Nearby(Vec<BusinessSearchDto>),
    Browse(BrowseResponse),
}

/// `/api/explore/phone`: the number, and as pages write it.
#[derive(Serialize)]
struct RevealedPhoneResponse {
    phone: Option<String>,
    display: Option<String>,
}

/// `/api/explore/services`: the same two shapes as the providers endpoint.
#[derive(Serialize)]
#[serde(untagged)]
enum ServicesResponse {
    Nearby(Vec<PublicServiceDto>),
    Browse(ServiceBrowseResponse),
}

/// The near-me search, when both coordinates were given.
fn geo_params(q: &ProvidersQuery) -> Option<GeoSearchParams> {
    let (Some(lat), Some(lng)) = (q.lat, q.lng) else {
        return None;
    };
    Some(GeoSearchParams {
        lat,
        lng,
        radius: q.radius.unwrap_or(RADIUS_DEFAULT_M),
        service_id: q.service_id,
    })
}

async fn browse_params(state: &AppState, q: ProvidersQuery) -> Result<BrowseParams, Error> {
    let sector = state
        .usecases
        .sector
        .chosen(q.sector.as_deref().unwrap_or_default())
        .await?;
    let name = q.name.filter(|n| !n.trim().is_empty());
    Ok(BrowseParams {
        sector: list_sector(
            sector.as_deref(),
            q.service_id,
            name.as_deref().unwrap_or_default(),
        ),
        service_id: q.service_id,
        name,
        sort: ProviderSort::parse(q.sort.as_deref()),
        page: q.page.unwrap_or(1),
    })
}

/// Who is asking, for the counts that tell visitors apart: anyone signed
/// in is not demand; anyone else is their address (`client_key`, in memory
/// only). A stale session cookie is nobody (`Viewer`).
fn visitor_of(viewer: &Viewer, ip: Option<&ClientIp>) -> Visitor {
    visitor(viewer.0.is_some(), ip)
}

/// A near-me search of the JSON API (the Zalo Mini App's): demand in that
/// area, found or not, recorded like the near-me page's. Asking for the
/// providers and the services of one place is one search (the repeat
/// filter), as is asking again. The list is not paged: every call is a
/// first view.
fn record_near(state: &AppState, geo: &GeoSearchParams, results: usize, visitor: Visitor) {
    state.usecases.demand.record_search(SearchInput {
        query: String::new(),
        category_id: geo.service_id,
        place: SearchPlace::Point {
            lat: geo.lat,
            lng: geo.lng,
        },
        results: i64::try_from(results).unwrap_or(i64::MAX),
        visitor,
        page: 1,
        refined: false,
    });
}

pub(crate) struct ExploreHandler;

impl ExploreHandler {
    /// GET /api/explore/providers
    /// Geo-search mode when `lat` + `lng` are present; paginated browse otherwise.
    pub async fn list_providers(
        viewer: Viewer,
        ip: Option<axum::Extension<ClientIp>>,
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<ProvidersQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let explore = &state.usecases.explore;
        Ok(Json(match geo_params(&q) {
            Some(geo) => {
                let mut found = explore.search_providers(geo.clone()).await?;
                // No client needs a phone here: none is given (harvesting).
                ExploreUseCase::clear_phones(&mut found);
                record_near(
                    &state,
                    &geo,
                    found.len(),
                    visitor_of(&viewer, ip.as_deref()),
                );
                ProvidersResponse::Nearby(found)
            }
            None => {
                let mut page = explore
                    .browse_providers(browse_params(&state, q).await?)
                    .await?;
                ExploreUseCase::clear_phones(&mut page.items);
                ProvidersResponse::Browse(page)
            }
        }))
    }

    /// GET /api/explore/services
    /// Near-me mode when `lat` + `lng` are present; paginated browse otherwise
    /// (`category_id`, `name` as the typed text, `sort`, `page`).
    pub async fn list_services(
        viewer: Viewer,
        phones: Phones,
        ip: Option<axum::Extension<ClientIp>>,
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<ProvidersQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let explore = &state.usecases.explore;
        // What it carries depends on the visitor (the phone cap): never kept by
        // a shared cache.
        let private = [(header::CACHE_CONTROL, "private, no-store")];
        Ok((
            private,
            Json(match geo_params(&q) {
                Some(geo) => {
                    let mut found = explore.search_services(geo.clone()).await?;
                    // The Zalo Mini App calls from this list: its phones, within
                    // the visitor's daily cap.
                    explore.apply_phone_cap(phones.viewer(), &mut found);
                    record_near(
                        &state,
                        &geo,
                        found.len(),
                        visitor_of(&viewer, ip.as_deref()),
                    );
                    ServicesResponse::Nearby(found)
                }
                None => {
                    let mut page = explore
                        .browse_services(browse_params(&state, q).await?)
                        .await?;
                    ExploreUseCase::clear_phones(&mut page.items);
                    ServicesResponse::Browse(page)
                }
            }),
        ))
    }

    /// GET /api/explore/services/{id}
    pub(crate) async fn get_service_by_id(
        State(state): State<AppState>,
        ApiPath(id): ApiPath<i32>,
    ) -> Result<impl IntoResponse, Error> {
        let mut service = state.usecases.explore.get_service(id).await?;
        ExploreUseCase::clear_phones(std::slice::from_mut(&mut service));
        Ok(Json(service))
    }

    /// GET /api/explore/providers/:id
    pub(crate) async fn get_provider_by_id(
        State(state): State<AppState>,
        ApiPath(id): ApiPath<i32>,
    ) -> Result<impl IntoResponse, Error> {
        let mut result = state.usecases.explore.get_provider_detail(id).await?;
        ExploreUseCase::clear_phones(std::slice::from_mut(&mut result));

        Ok(Json(result))
    }

    /// GET /api/explore/featured?sector=
    pub async fn get_explore_data(
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<SectorQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let sector = state.usecases.sector.chosen(&q.sector).await?;
        let mut data = state
            .usecases
            .explore
            .get_explore_data(sector.as_deref())
            .await?;
        ExploreUseCase::clear_phones(&mut data.featured_services);
        ExploreUseCase::clear_phones(&mut data.featured_providers);
        ExploreUseCase::clear_phones(&mut data.featured_products);
        Ok(Json(data))
    }

    /// GET /api/explore/alerts?sector= — the alerts in force today for that
    /// sector (and every sector); with none, all of them, as the home page.
    pub(crate) async fn list_alerts(
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<SectorQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let sector = state.usecases.sector.chosen(&q.sector).await?;
        Ok(Json(state.usecases.alert.live(sector.as_deref()).await?))
    }

    /// GET /api/explore/features — which parts of the platform the caller
    /// sees (`{ "prices": true, … }` by `Feature::code`): the Zalo Mini App
    /// shows a tab only for one that is on. A part in preview is shown
    /// only to a caller with `feature.preview`.
    pub async fn features(
        Viewer(viewer): Viewer,
        State(state): State<AppState>,
    ) -> Result<impl IntoResponse, Error> {
        let may_preview = viewer.is_some_and(|a| a.can(PERM_FEATURE_PREVIEW));
        let settings = state.usecases.settings.current().await?;
        Ok(Json(settings.features_shown(may_preview)))
    }

    /// GET /api/explore/categories?type=product|service
    pub async fn get_categories(
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<CategoriesQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let result = state
            .usecases
            .explore
            .get_categories(q.cat_type.as_deref())
            .await?;

        Ok(Json(result))
    }

    /// GET /api/explore/locations
    pub async fn get_locations(State(state): State<AppState>) -> Result<impl IntoResponse, Error> {
        let result = state.usecases.explore.get_locations().await?;

        Ok(Json(result))
    }

    /// POST /api/explore/calls — `{ kind, id, channel? }` of the card or page whose
    /// call button was tapped; 204. Rate-limited like the contact form. A
    /// stale session cookie is nobody (`Viewer`): the tap still counts.
    pub async fn record_call(
        viewer: Viewer,
        ip: Option<axum::Extension<ClientIp>>,
        State(state): State<AppState>,
        ApiJson(req): ApiJson<CallRequest>,
    ) -> Result<impl IntoResponse, Error> {
        state
            .usecases
            .explore
            .record_call(CallInput {
                kind: req.kind,
                id: req.id,
                channel: req.channel,
                // One visitor's repeated taps are one lead.
                visitor: visitor_of(&viewer, ip.as_deref()),
            })
            .await?;
        Ok(StatusCode::NO_CONTENT)
    }

    /// GET /api/explore/phone?kind=&id= — the number a list card's call
    /// button reveals (cards carry none): `{ phone, display }`, both null
    /// past the visitor's daily phone cap. Not a lead: the call that follows
    /// is. Rate-limited like the call log; never kept by a shared cache.
    pub async fn reveal_phone(
        phones: Phones,
        State(state): State<AppState>,
        ApiQuery(q): ApiQuery<RevealQuery>,
    ) -> Result<impl IntoResponse, Error> {
        let revealed = state
            .usecases
            .explore
            .reveal_phone(phones.viewer(), &q.kind, q.id)
            .await?;
        let display = revealed.phone.as_deref().map(format_phone);
        Ok((
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(RevealedPhoneResponse {
                phone: revealed.phone,
                display,
            }),
        ))
    }

    /// POST /api/explore/contact
    pub async fn contact_request(
        ip: Option<axum::Extension<ClientIp>>,
        State(state): State<AppState>,
        ApiJson(req): ApiJson<InquiryRequest>,
    ) -> Result<impl IntoResponse, Error> {
        let result = state
            .usecases
            .explore
            .contact_request(ContactInput {
                business_id: req.business_id,
                topic: req.topic,
                requester_name: req.requester_name,
                requester_phone: req.requester_phone,
                note: req.note,
                service_id: req.service_id,
                product_id: req.product_id,
                client: client_key(ip.as_deref()),
            })
            .await?;

        Ok((StatusCode::CREATED, Json(result)))
    }

    /// GET /api/explore/providers/{id}/reviews — the shown reviews: count,
    /// average and the newest.
    pub async fn list_reviews(
        State(state): State<AppState>,
        ApiPath(id): ApiPath<i32>,
    ) -> Result<impl IntoResponse, Error> {
        let result = state.usecases.review.list_public(id).await?;
        Ok(Json(result))
    }

    /// POST /api/explore/reviews — 201; the review waits for an admin.
    /// Rate-limited like the contact form.
    pub(crate) async fn submit_review(
        State(state): State<AppState>,
        ApiJson(req): ApiJson<ReviewRequest>,
    ) -> Result<impl IntoResponse, Error> {
        let result = state.usecases.review.submit(req.into()).await?;
        Ok((StatusCode::CREATED, Json(result)))
    }
}
