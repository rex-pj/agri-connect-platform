use std::{collections::HashSet, sync::Arc, time::Duration};

use chrono::Utc;
use tracing::warn;

use domain::{
    constants::{
        CALL_CHANNELS, CALL_CHANNEL_PHONE, CALL_KIND_PRODUCT, CALL_KIND_PROVIDER, CALL_KIND_SERVICE,
    },
    events::{Change, DomainEvent, Entity},
    models::{
        business::BusinessBrowse,
        call::NewCallClick,
        inquiry::NewInquiry,
        service::{PublicService, PublicServiceFilter},
    },
    repositories::{
        business_repository_trait::BusinessRepositoryTrait,
        call_repository_trait::CallRepositoryTrait,
        category_repository_trait::CategoryRepositoryTrait,
        inquiry_repository_trait::InquiryRepositoryTrait,
        location_repository_trait::LocationRepositoryTrait,
        product_repository_trait::ProductRepositoryTrait,
        service_repository_trait::ServiceRepositoryTrait,
    },
    Error, ErrorCode, Result, Validation,
};

use crate::{
    authz::Actor,
    catalogue::PERM_PROVIDER_MANAGE,
    constants::{
        CALL_REPEAT_SECS, CONTACT_CLIENT_WINDOW_SECS, CONTACT_REQUESTS_PER_CLIENT_AND_PROVIDER,
        FEATURED_PRODUCTS_COUNT, FEATURED_PROVIDERS_COUNT, FEATURED_SERVICES_COUNT,
        GEO_RESULTS_MAX, INQUIRY_KEEP_DAYS, INQUIRY_PURGE_BATCH, NOTE_MAX_LEN, PAGE_SIZE,
        PHONES_PER_BLOCK_PER_DAY, PHONES_PER_VISITOR_PER_DAY, PHONE_CAP_KEYS_MAX,
        PHONE_CAP_WINDOW_SECS, RADIUS_MAX_M, RADIUS_MIN_M, REQUESTER_NAME_MAX_LEN,
        SERVICES_PER_BUSINESS_MAX, TOPIC_MAX_LEN,
    },
    hashing::sha256_hex,
    inputs::{BrowseParams, CallInput, ContactInput, GeoSearchParams, PhoneViewer, Visitor},
    outputs::{
        BrowseResponse, BusinessBrowseDto, BusinessDetailDto, BusinessSearchDto, CategoryDto,
        ExploreData, InquiryCreatedDto, LocationDto, PagedResponse, ProductDto, PublicServiceDto,
        RevealedPhone, ServiceBrowseResponse, ServiceDto, ShowsPhone,
    },
    pagination::{paginate_public, public_total_pages, total_or_count},
    ports::EventBus,
    repeats::{DistinctCounter, RepeatFilter, WindowCounter},
    usecases::demand_usecase::{vn_midnight, vn_today},
    validation::{non_blank, point_wkt, search_text, validate_coordinates, validate_phone},
};

/// The one key of the count of visitors capped in a window (the log line).
const PHONE_CAP_LOG_KEY: &str = "capped";

/// A public call button's record and the business it rings
/// (`ExploreUseCase::call_target`).
struct CallTarget {
    business_id: i32,
    service_id: Option<i32>,
    product_id: Option<i32>,
    phone: String,
}

// ── Use case ──────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct ExploreUseCase {
    business_repo: Arc<dyn BusinessRepositoryTrait + Send + Sync>,
    category_repo: Arc<dyn CategoryRepositoryTrait + Send + Sync>,
    inquiry_repo: Arc<dyn InquiryRepositoryTrait + Send + Sync>,
    location_repo: Arc<dyn LocationRepositoryTrait + Send + Sync>,
    product_repo: Arc<dyn ProductRepositoryTrait + Send + Sync>,
    service_repo: Arc<dyn ServiceRepositoryTrait + Send + Sync>,
    call_repo: Arc<dyn CallRepositoryTrait + Send + Sync>,
    /// Announces new inquiries (the provider is emailed).
    events: Arc<dyn EventBus>,
    /// Call and Zalo taps counted lately: a repeat within `CALL_REPEAT_SECS`
    /// is not another lead.
    recent_taps: RepeatFilter,
    /// Contact requests sent lately, by client and provider (hashed):
    /// at most `CONTACT_REQUESTS_PER_CLIENT_AND_PROVIDER` a window.
    contacts_by_client: WindowCounter,
    /// The businesses whose phone each visitor was shown (hashed key, ids):
    /// at most `PHONES_PER_VISITOR_PER_DAY` a `PHONE_CAP_WINDOW_SECS`.
    phones_by_visitor: DistinctCounter,
    /// The businesses whose phone each IPv6 /48 was shown (hashed key, ids):
    /// at most `PHONES_PER_BLOCK_PER_DAY` a `PHONE_CAP_WINDOW_SECS`.
    phones_by_block: DistinctCounter,
    /// Visitors already logged as capped this window (hashed), so each is
    /// logged once.
    capped_visitors: RepeatFilter,
    /// How many visitors reached the cap this window (one fixed key): what
    /// the log line says, never who.
    capped_count: WindowCounter,
}

/// Everything `ExploreUseCase` depends on, named so wiring cannot swap two
/// repos of compatible types by position.
pub struct ExploreDeps {
    pub business_repo: Arc<dyn BusinessRepositoryTrait + Send + Sync>,
    pub category_repo: Arc<dyn CategoryRepositoryTrait + Send + Sync>,
    pub inquiry_repo: Arc<dyn InquiryRepositoryTrait + Send + Sync>,
    pub location_repo: Arc<dyn LocationRepositoryTrait + Send + Sync>,
    pub product_repo: Arc<dyn ProductRepositoryTrait + Send + Sync>,
    pub service_repo: Arc<dyn ServiceRepositoryTrait + Send + Sync>,
    pub call_repo: Arc<dyn CallRepositoryTrait + Send + Sync>,
    pub events: Arc<dyn EventBus>,
}

impl ExploreUseCase {
    pub fn new(d: ExploreDeps) -> Self {
        Self {
            business_repo: d.business_repo,
            category_repo: d.category_repo,
            inquiry_repo: d.inquiry_repo,
            location_repo: d.location_repo,
            product_repo: d.product_repo,
            service_repo: d.service_repo,
            call_repo: d.call_repo,
            events: d.events,
            recent_taps: RepeatFilter::default(),
            contacts_by_client: WindowCounter::default(),
            phones_by_visitor: DistinctCounter::with_key_limit(PHONE_CAP_KEYS_MAX),
            phones_by_block: DistinctCounter::with_key_limit(PHONE_CAP_KEYS_MAX),
            capped_visitors: RepeatFilter::default(),
            capped_count: WindowCounter::default(),
        }
    }

    /// The nearest providers, at most `GEO_RESULTS_MAX` (the JSON API).
    pub async fn search_providers(
        &self,
        params: GeoSearchParams,
    ) -> Result<Vec<BusinessSearchDto>> {
        let point_wkt = geo_point(&params)?;
        self.providers_near(&point_wkt, &params, GEO_RESULTS_MAX, 0)
            .await
    }

    /// One page of the providers near a point, nearest first (the near-me
    /// page's shops tab).
    pub async fn search_providers_page(
        &self,
        params: GeoSearchParams,
        page: i64,
    ) -> Result<PagedResponse<BusinessSearchDto>> {
        let point_wkt = geo_point(&params)?;
        let (page, offset) = paginate_public(page);
        let items = self
            .providers_near(&point_wkt, &params, PAGE_SIZE, offset)
            .await?;
        let total = total_or_count(offset, items.len(), PAGE_SIZE, || {
            self.business_repo
                .count_geo(&point_wkt, params.radius, params.service_id)
        })
        .await?;
        Ok(PagedResponse::public(items, total, page))
    }

    async fn providers_near(
        &self,
        point_wkt: &str,
        params: &GeoSearchParams,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<BusinessSearchDto>> {
        let results = self
            .business_repo
            .search_geo(point_wkt, params.radius, params.service_id, limit, offset)
            .await?;

        Ok(results
            .into_iter()
            .map(|b| BusinessSearchDto {
                id: b.id,
                name: b.name,
                phone: Some(b.phone),
                address: b.address,
                is_verified: b.is_verified,
                distance_m: b.distance_m,
                services: b.services,
            })
            .collect())
    }

    pub async fn browse_providers(&self, params: BrowseParams) -> Result<BrowseResponse> {
        let (page, offset) = paginate_public(params.page);

        let filter = PublicServiceFilter {
            category_id: params.service_id,
            sector: params.sector,
            text: search_text(params.name)?,
        };
        let providers = self
            .business_repo
            .browse(&filter, params.sort, PAGE_SIZE, offset)
            .await?;
        let total = total_or_count(offset, providers.len(), PAGE_SIZE, || {
            self.business_repo.count_browse(&filter)
        })
        .await?;

        Ok(BrowseResponse {
            items: providers.into_iter().map(map_business_browse).collect(),
            total,
            page,
            per_page: PAGE_SIZE,
            total_pages: public_total_pages(total),
        })
    }

    // ── Services as farmers see them ─────────────────────────────────────────

    /// One page of the service listing; `service_id` in the params is the
    /// category, `name` the typed text (service name, description, business).
    pub async fn browse_services(&self, params: BrowseParams) -> Result<ServiceBrowseResponse> {
        let (page, offset) = paginate_public(params.page);
        let filter = PublicServiceFilter {
            category_id: params.service_id,
            sector: params.sector,
            text: search_text(params.name)?,
        };
        let items = self
            .service_repo
            .browse_public(&filter, params.sort, PAGE_SIZE, offset)
            .await?;
        let total = total_or_count(offset, items.len(), PAGE_SIZE, || {
            self.service_repo.count_public(&filter)
        })
        .await?;
        Ok(ServiceBrowseResponse {
            items: items.into_iter().map(PublicServiceDto::from).collect(),
            total,
            page,
            per_page: PAGE_SIZE,
            total_pages: public_total_pages(total),
        })
    }

    /// Services whose business is within the radius, nearest first, at most
    /// `GEO_RESULTS_MAX` (the JSON API).
    pub async fn search_services(&self, params: GeoSearchParams) -> Result<Vec<PublicServiceDto>> {
        let point_wkt = geo_point(&params)?;
        self.services_near(&point_wkt, &params, GEO_RESULTS_MAX, 0)
            .await
    }

    /// One page of the services near a point, nearest first (the near-me
    /// page's services tab).
    pub async fn search_services_page(
        &self,
        params: GeoSearchParams,
        page: i64,
    ) -> Result<PagedResponse<PublicServiceDto>> {
        let point_wkt = geo_point(&params)?;
        let (page, offset) = paginate_public(page);
        let items = self
            .services_near(&point_wkt, &params, PAGE_SIZE, offset)
            .await?;
        let total = total_or_count(offset, items.len(), PAGE_SIZE, || {
            self.service_repo
                .count_geo_public(&point_wkt, params.radius, params.service_id)
        })
        .await?;
        Ok(PagedResponse::public(items, total, page))
    }

    async fn services_near(
        &self,
        point_wkt: &str,
        params: &GeoSearchParams,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PublicServiceDto>> {
        let results = self
            .service_repo
            .search_geo_public(point_wkt, params.radius, params.service_id, limit, offset)
            .await?;
        Ok(results.into_iter().map(PublicServiceDto::from).collect())
    }

    pub async fn get_service(&self, id: i32) -> Result<PublicServiceDto> {
        self.service_repo
            .find_public(id)
            .await?
            .map(PublicServiceDto::from)
            .ok_or_else(|| Error::new(ErrorCode::ServiceNotFound))
    }

    /// The service, product or provider (`kind`, `id`) a public call button
    /// is on, as farmers can see it, with the business it rings: what a tap
    /// is counted against and what a card's reveal answers.
    async fn call_target(&self, kind: &str, id: i32) -> Result<CallTarget> {
        Ok(match kind {
            CALL_KIND_SERVICE => {
                let service = self
                    .service_repo
                    .find_public(id)
                    .await?
                    .ok_or_else(|| Error::new(ErrorCode::ServiceNotFound))?;
                CallTarget {
                    business_id: service.business_id,
                    service_id: Some(service.id),
                    product_id: None,
                    phone: service.business_phone,
                }
            }
            CALL_KIND_PRODUCT => {
                let product = self
                    .product_repo
                    .find_by_id(id)
                    .await?
                    .ok_or_else(|| Error::new(ErrorCode::ProductNotFound))?;
                CallTarget {
                    business_id: product.business_id,
                    service_id: None,
                    product_id: Some(product.id),
                    phone: product.vendor_phone,
                }
            }
            CALL_KIND_PROVIDER => {
                let provider = self
                    .business_repo
                    .find_detail(id)
                    .await?
                    .ok_or_else(|| Error::new(ErrorCode::ProviderNotFound))?;
                CallTarget {
                    business_id: provider.id,
                    service_id: None,
                    product_id: None,
                    phone: provider.phone,
                }
            }
            _ => return Err(Error::new(ErrorCode::InvalidCallTarget)),
        })
    }

    /// The phone a list card's "call" button reveals on a tap (cards carry
    /// none): that of the business `kind` / `id` rings, within the viewer's
    /// daily cap (`apply_phone_cap`, the same count as the pages'). A reveal
    /// is not a lead: only the call that follows is (`record_call`).
    pub async fn reveal_phone(
        &self,
        viewer: &PhoneViewer,
        kind: &str,
        id: i32,
    ) -> Result<RevealedPhone> {
        let target = self.call_target(kind, id).await?;
        let mut revealed = RevealedPhone {
            business_id: target.business_id,
            phone: Some(target.phone),
        };
        self.apply_phone_cap(viewer, std::slice::from_mut(&mut revealed));
        Ok(revealed)
    }

    /// Records a tap on a public call button. The business is looked up from
    /// the service, product or provider the button was on, so a request can
    /// only count a call for something farmers can actually see.
    pub async fn record_call(&self, input: CallInput) -> Result<()> {
        let channel = input
            .channel
            .unwrap_or_else(|| CALL_CHANNEL_PHONE.to_owned());
        if !CALL_CHANNELS.contains(&channel.as_str()) {
            return Err(Error::new(ErrorCode::InvalidCallTarget));
        }
        let CallTarget {
            business_id,
            service_id,
            product_id,
            ..
        } = self.call_target(&input.kind, input.id).await?;
        // An admin, provider or partner trying a button is not demand.
        let Visitor::Anonymous { key } = &input.visitor else {
            return Ok(());
        };
        // The same visitor ringing the same business again is the same lead.
        // A visitor with no address to tell apart is always counted.
        if !key.is_empty() {
            let fingerprint = sha256_hex(format!("{key}|{business_id}|{channel}"));
            let window = Duration::from_secs(CALL_REPEAT_SECS);
            if !self.recent_taps.first_in_window(fingerprint, window) {
                return Ok(());
            }
        }
        self.call_repo
            .record(NewCallClick {
                business_id,
                service_id,
                product_id,
                channel,
            })
            .await
    }

    pub async fn get_provider_detail(&self, id: i32) -> Result<BusinessDetailDto> {
        let detail = self
            .business_repo
            .find_detail(id)
            .await?
            .ok_or_else(|| Error::new(ErrorCode::ProviderNotFound))?;

        Ok(BusinessDetailDto {
            id: detail.id,
            name: detail.name,
            phone: Some(detail.phone),
            description: detail.description,
            address: detail.address,
            is_verified: detail.is_verified,
            services: detail
                .services
                .into_iter()
                .map(|s| ServiceDto {
                    id: s.id,
                    name: s.name,
                    description: s.description,
                    price_note: s.price_note,
                    category: s.category,
                    category_icon: s.category_icon,
                    image_file_id: s.image_file_id,
                })
                .collect(),
        })
    }

    /// The featured services, providers and products; `sector` keeps those of
    /// that sector and of every sector, as the lists do.
    pub async fn get_explore_data(&self, sector: Option<&str>) -> Result<ExploreData> {
        // Enough candidates that even providers listing the most services
        // cannot crowd out the others before one per provider is kept.
        let candidates = FEATURED_SERVICES_COUNT as i64 * SERVICES_PER_BUSINESS_MAX as i64;
        let (featured_businesses, featured_product_views, service_candidates) = tokio::try_join!(
            self.business_repo
                .featured(FEATURED_PROVIDERS_COUNT, sector),
            self.product_repo.featured(FEATURED_PRODUCTS_COUNT, sector),
            self.service_repo.featured_candidates(candidates, sector),
        )?;

        Ok(ExploreData {
            featured_services: pick_featured(service_candidates, FEATURED_SERVICES_COUNT, today())
                .into_iter()
                .map(PublicServiceDto::from)
                .collect(),
            featured_providers: featured_businesses
                .into_iter()
                .map(map_business_browse)
                .collect(),
            featured_products: featured_product_views
                .into_iter()
                .map(ProductDto::from)
                .collect(),
        })
    }

    /// One page of the live products whose seller is within the radius,
    /// nearest first (the near-me page's supplies tab). Products have no
    /// service category, so `service_id` in the params is not used.
    pub async fn search_products_page(
        &self,
        params: GeoSearchParams,
        page: i64,
    ) -> Result<PagedResponse<ProductDto>> {
        let point_wkt = geo_point(&params)?;
        let (page, offset) = paginate_public(page);
        let rows = self
            .product_repo
            .search_geo(&point_wkt, params.radius, PAGE_SIZE, offset)
            .await?;
        let total = total_or_count(offset, rows.len(), PAGE_SIZE, || {
            self.product_repo.count_geo(&point_wkt, params.radius)
        })
        .await?;
        let items = rows.into_iter().map(ProductDto::from).collect();
        Ok(PagedResponse::public(items, total, page))
    }

    /// Clears the farmer's name, phone and note of every contact request
    /// sent before the Vietnam midnight `INQUIRY_KEEP_DAYS` days before
    /// today, `INQUIRY_PURGE_BATCH` at a time; the rows stay (status, dates,
    /// the lead they counted, the review written from them). How many were
    /// cleared. Run daily by the server; again, it clears nothing more.
    pub async fn purge_old_inquiries(&self, now: chrono::DateTime<Utc>) -> Result<u64> {
        let cutoff = vn_midnight(vn_today(now)? - chrono::Duration::days(INQUIRY_KEEP_DAYS))?;
        let mut cleared = 0;
        loop {
            let rows = self
                .inquiry_repo
                .clear_contacts_before(cutoff, INQUIRY_PURGE_BATCH)
                .await?;
            cleared += rows;
            if rows < INQUIRY_PURGE_BATCH {
                return Ok(cleared);
            }
        }
    }

    /// The single home of the inquiry rules; every contact form posts here.
    /// A chosen service must be one the provider shows publicly; its name is
    /// the topic when none was typed. A request sent from a supply's page is
    /// stored as about that supply.
    pub async fn contact_request(&self, input: ContactInput) -> Result<InquiryCreatedDto> {
        let requester_name = input.requester_name.trim().to_owned();
        let requester_phone = input.requester_phone.trim().to_owned();
        let note = non_blank(input.note);

        let provider = self.business_repo.find_detail(input.business_id).await?;
        let service = input.service_id.map(|id| {
            provider
                .as_ref()
                .and_then(|p| p.services.iter().find(|s| s.id == id))
        });
        let topic = match (input.topic.trim(), service.flatten()) {
            ("", Some(s)) => s.name.clone(),
            (typed, _) => typed.to_owned(),
        };

        Validation::new()
            .check(
                provider.is_some() && service.is_some_and(|s| s.is_none()),
                "service_id",
                ErrorCode::ServiceNotOffered,
            )
            .check(
                requester_name.is_empty(),
                "requester_name",
                ErrorCode::RequesterNameRequired,
            )
            .check_with(
                requester_name.chars().count() > REQUESTER_NAME_MAX_LEN,
                "requester_name",
                ErrorCode::RequesterNameTooLong,
                ("name_max", REQUESTER_NAME_MAX_LEN),
            )
            .rule("requester_phone", validate_phone(&requester_phone))
            .check(topic.is_empty(), "topic", ErrorCode::TopicRequired)
            .check_with(
                topic.chars().count() > TOPIC_MAX_LEN,
                "topic",
                ErrorCode::TopicTooLong,
                ("topic_max", TOPIC_MAX_LEN),
            )
            .check_with(
                note.as_deref()
                    .is_some_and(|n| n.chars().count() > NOTE_MAX_LEN),
                "note",
                ErrorCode::NoteTooLong,
                ("note_max", NOTE_MAX_LEN),
            )
            .finish()?;

        if provider.is_none() {
            return Err(Error::new(ErrorCode::ProviderNotFound));
        }

        // The supply the form was on, when it is still this provider's. The
        // farmer chose no supply in the form, so one that is gone since is
        // left out, never an error; a chosen service is what the request is
        // about.
        let product_id = match input.product_id.filter(|_| input.service_id.is_none()) {
            Some(id) => self
                .product_repo
                .find_by_id(id)
                .await?
                .filter(|p| p.business_id == input.business_id)
                .map(|p| p.id),
            None => None,
        };

        // One client writes to one provider at most so often: each request
        // emails the provider and counts as a lead. The slot is taken
        // (checked and counted in one step, so requests sent at once cannot
        // all pass) and given back if the request is not stored. Hashed:
        // the counter never holds an address.
        let window = Duration::from_secs(CONTACT_CLIENT_WINDOW_SECS);
        let client_key = (!input.client.is_empty())
            .then(|| sha256_hex(format!("{}|{}", input.client, input.business_id)));
        if let Some(key) = &client_key {
            if !self
                .contacts_by_client
                .take(key, window, CONTACT_REQUESTS_PER_CLIENT_AND_PROVIDER)
            {
                return Err(Error::new(ErrorCode::ContactDailyLimit));
            }
        }
        let created = self
            .inquiry_repo
            .create(NewInquiry {
                business_id: input.business_id,
                service_id: input.service_id,
                product_id,
                topic,
                requester_name,
                requester_phone,
                note,
            })
            .await;
        let id = match created {
            Ok(id) => id,
            Err(e) => {
                if let Some(key) = &client_key {
                    self.contacts_by_client.give_back(key);
                }
                return Err(e);
            }
        };

        // No actor: the farmer is not signed in.
        self.events
            .publish(DomainEvent {
                actor_id: None,
                entity: Entity::Inquiry,
                entity_id: id,
                change: Change::Created,
                reason: None,
            })
            .await;

        Ok(InquiryCreatedDto { id })
    }

    pub async fn get_categories(&self, type_filter: Option<&str>) -> Result<Vec<CategoryDto>> {
        let categories = self.category_repo.list(type_filter).await?;

        Ok(categories.into_iter().map(CategoryDto::from).collect())
    }

    /// Who is shown providers' phones: resolved once per request, so the cap
    /// costs no query per list. `client` is the client address key (an IPv6
    /// /64), `block` the wider IPv6 block (/48) it belongs to, if any; both
    /// are hashed here and never kept as addresses. Exempt: an admin
    /// managing providers, a viewer with no client known. A provider's own
    /// business is looked up once, for a signed-in viewer only.
    pub async fn phone_viewer(
        &self,
        actor: Option<&Actor>,
        client: &str,
        block: Option<&str>,
    ) -> Result<PhoneViewer> {
        let exempt = client.is_empty() || actor.is_some_and(|a| a.can(PERM_PROVIDER_MANAGE));
        let own = match actor {
            Some(actor) if !exempt => {
                self.business_repo
                    .get_business_id_by_user(actor.user_id)
                    .await?
            }
            _ => None,
        };
        Ok(PhoneViewer {
            exempt,
            own,
            visitor: sha256_hex(client),
            block: block.map(sha256_hex),
        })
    }

    /// Leaves out the phone of every business past the viewer's daily cap:
    /// one visitor is shown the phones of at most
    /// `PHONES_PER_VISITOR_PER_DAY` distinct businesses a
    /// `PHONE_CAP_WINDOW_SECS` (pages and the near-me JSON together), and one
    /// IPv6 block at most `PHONES_PER_BLOCK_PER_DAY`, taken in `items`'
    /// order; a business already shown stays shown. The visitor is checked
    /// first, so a capped visitor never uses its block's slots. Never capped:
    /// an exempt viewer, a provider on its own business. A visitor's first
    /// refusal in a window is logged with how many were capped, never who.
    pub fn apply_phone_cap<T: ShowsPhone>(&self, viewer: &PhoneViewer, items: &mut [T]) {
        if viewer.exempt {
            return;
        }
        let window = Duration::from_secs(PHONE_CAP_WINDOW_SECS);
        let mut refused = false;
        for item in items.iter_mut() {
            let business = item.phone_business_id();
            if viewer.own == Some(business) {
                continue;
            }
            let id = business.to_string();
            let shown = self.phones_by_visitor.admit(
                &viewer.visitor,
                &id,
                window,
                PHONES_PER_VISITOR_PER_DAY,
            ) && {
                let block_ok = viewer.block.as_deref().is_none_or(|block| {
                    self.phones_by_block
                        .admit(block, &id, window, PHONES_PER_BLOCK_PER_DAY)
                });
                // Refused by the block: the visitor did not see it either.
                if !block_ok {
                    self.phones_by_visitor.release(&viewer.visitor, &id);
                }
                block_ok
            };
            if !shown {
                item.clear_phone();
                refused = true;
            }
        }
        if refused
            && self
                .capped_visitors
                .first_in_window(viewer.visitor.clone(), window)
        {
            let capped_today = self.capped_count.hit(PHONE_CAP_LOG_KEY.to_owned(), window);
            warn!(capped_today, "a visitor reached the daily phone cap");
        }
    }

    /// Leaves out every phone: the JSON answers no client needs it in.
    pub fn clear_phones<T: ShowsPhone>(items: &mut [T]) {
        items.iter_mut().for_each(ShowsPhone::clear_phone);
    }

    /// Forgets the phone views whose window has passed (bounded memory).
    pub fn forget_old_phone_views(&self) {
        let window = Duration::from_secs(PHONE_CAP_WINDOW_SECS);
        self.phones_by_visitor.forget_older_than(window);
        self.phones_by_block.forget_older_than(window);
        self.capped_visitors.forget_older_than(window);
        self.capped_count.forget_older_than(window);
    }

    /// Forgets the taps and contact requests whose window has passed
    /// (bounded memory).
    pub fn forget_old_taps(&self) {
        self.recent_taps
            .forget_older_than(Duration::from_secs(CALL_REPEAT_SECS));
        self.contacts_by_client
            .forget_older_than(Duration::from_secs(CONTACT_CLIENT_WINDOW_SECS));
    }

    pub async fn get_locations(&self) -> Result<Vec<LocationDto>> {
        let locations = self.location_repo.list_active().await?;

        Ok(locations
            .into_iter()
            .map(|l| LocationDto {
                id: l.id,
                label: l.label,
                lat: l.lat,
                lng: l.lng,
            })
            .collect())
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn map_business_browse(b: BusinessBrowse) -> BusinessBrowseDto {
    BusinessBrowseDto {
        id: b.id,
        name: b.name,
        phone: Some(b.phone),
        address: b.address,
        is_verified: b.is_verified,
        services: b.services,
        created_on: b.created_on,
    }
}

/// The search point of a near-me query, once its coordinates and radius pass.
fn geo_point(params: &GeoSearchParams) -> Result<String> {
    validate_coordinates(params.lat, params.lng)?;
    if !(RADIUS_MIN_M..=RADIUS_MAX_M).contains(&params.radius) {
        return Err(Error::new(ErrorCode::RadiusOutOfRange)
            .with_param("min", RADIUS_MIN_M)
            .with_param("max", RADIUS_MAX_M));
    }
    Ok(point_wkt(params.lat, params.lng))
}

/// The featured services, at most `count`, chosen from `candidates` (photo
/// first, then newest):
/// - one per provider (its first candidate): a provider listing many
///   services takes one place, not all;
/// - providers take turns: the order is rotated by `day`, so every verified
///   provider reaches the home page in its turn, not only the newest few;
///   those with a photo still come before those without;
/// - every category once before any repeats, so six spraying crews never
///   hide the only dredger.
fn pick_featured(candidates: Vec<PublicService>, count: usize, day: i64) -> Vec<PublicService> {
    let mut seen = HashSet::new();
    let (mut with_photo, mut without): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .filter(|s| seen.insert(s.business_id))
        .partition(|s| s.image_file_id.is_some());
    for group in [&mut with_photo, &mut without] {
        if !group.is_empty() {
            let shift = day.rem_euclid(group.len() as i64) as usize;
            group.rotate_left(shift);
        }
    }
    with_photo.append(&mut without);

    let mut categories = HashSet::new();
    let (mut picked, repeats): (Vec<_>, Vec<_>) = with_photo
        .into_iter()
        .partition(|s| categories.insert(s.category_id));
    picked.extend(repeats);
    picked.truncate(count);
    picked
}

/// Whole days since the Unix epoch: the turn the featured providers are in.
fn today() -> i64 {
    Utc::now().timestamp().div_euclid(SECONDS_PER_DAY)
}

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: i32, business_id: i32, category_id: i32, photo: bool) -> PublicService {
        PublicService {
            id,
            name: format!("Dịch vụ {id}"),
            description: None,
            price_note: None,
            category_id,
            category: String::new(),
            category_slug: String::new(),
            category_icon: None,
            image_file_id: photo.then(uuid::Uuid::new_v4),
            business_id,
            business_name: String::new(),
            business_phone: String::new(),
            business_address: None,
            business_verified: true,
            created_on: Utc::now(),
            distance_m: None,
        }
    }

    fn ids(services: &[PublicService]) -> Vec<i32> {
        services.iter().map(|s| s.id).collect()
    }

    #[test]
    fn one_place_per_provider() {
        let picked = pick_featured(
            vec![
                service(1, 10, 1, true),
                service(2, 10, 2, true),
                service(3, 20, 3, true),
            ],
            6,
            0,
        );
        assert_eq!(ids(&picked), [1, 3]);
    }

    #[test]
    fn providers_take_turns_day_by_day_photos_first() {
        let candidates = || {
            vec![
                service(1, 10, 1, true),
                service(2, 20, 2, true),
                service(3, 30, 3, true),
                service(4, 40, 4, false),
            ]
        };
        assert_eq!(ids(&pick_featured(candidates(), 2, 0)), [1, 2]);
        assert_eq!(ids(&pick_featured(candidates(), 2, 1)), [2, 3]);
        assert_eq!(ids(&pick_featured(candidates(), 2, 2)), [3, 1]);
        // Without a photo: after every provider with one.
        assert_eq!(ids(&pick_featured(candidates(), 6, 1)), [2, 3, 1, 4]);
    }

    #[test]
    fn every_category_before_a_repeat() {
        let picked = pick_featured(
            vec![
                service(1, 10, 1, true),
                service(2, 20, 1, true),
                service(3, 30, 2, true),
            ],
            2,
            0,
        );
        assert_eq!(ids(&picked), [1, 3], "the second spraying crew waits");
    }
}
