//! Request cookies, and the one-time "flash" notice a form leaves for the page
//! it redirects to (Post/Redirect/Get). A flash is a cookie rather than a
//! `?sent=1` query: a shared or reloaded URL must not claim "sent" again.

use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts, HeaderMap, HeaderValue},
    response::Response,
};
use serde::Serialize;

/// The value of cookie `name`, if present and non-empty.
pub(crate) fn request_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty())
}

const FLASH_COOKIE: &str = "flash";
/// Long enough to survive the redirect on a slow connection, short enough
/// that an abandoned one does not show up on some later page.
const FLASH_MAX_AGE_SECS: u32 = 60;

/// Notices a form can leave for the next page. The wire names are cookie
/// values; the page template branches on the serialized name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Flash {
    ContactSent,
    PasswordReset,
    DemoLoaded,
    DemoRemoved,
    PasswordChanged,
    EmailVerificationSent,
    RoleSaved,
    UserRoleChanged,
    UserActivated,
    UserDeactivated,
    CategoryCreated,
    CategorySaved,
    CategoryHidden,
    CategoryShown,
    LocationCreated,
    LocationSaved,
    LocationHidden,
    LocationShown,
    LocationDeleted,
    LocationsCreated,
    LocationsCreatedSomeExisted,
    ProviderVerified,
    ProviderUnverified,
    ProviderAccountAssigned,
    ProviderAccountUnlinked,
    ProviderActivated,
    ProviderDeactivated,
    ProviderCreated,
    ProviderSaved,
    ReviewSent,
    ReviewReplied,
    SponsoredRemoved,
    SponsoredAdded,
    ContractDeleted,
    ContractCreated,
    ContractSaved,
    PartnerAccountAssigned,
    PartnerDeactivated,
    PartnerActivated,
    PartnerSaved,
    PartnerCreated,
    ProductHidden,
    ProductShown,
    ProductDeleted,
    ServiceCreated,
    ServiceSaved,
    ServiceHidden,
    ServiceShown,
    ServiceDeleted,
    ImageRemoved,
    InquiryStatusSaved,
    ReviewHidden,
    ReviewShown,
    ProfileSaved,
    ProductCreated,
    ProductSaved,
    PriceRecorded,
    PriceDeleted,
    CommodityCreated,
    CommoditySaved,
    CommodityHidden,
    CommodityShown,
    SectorCreated,
    SectorSaved,
    SectorHidden,
    SectorShown,
    AlertKindCreated,
    AlertKindSaved,
    AlertKindHidden,
    AlertKindShown,
    CropCreated,
    CropSaved,
    CropHidden,
    CropShown,
    AlertCreated,
    AlertSaved,
    AlertHidden,
    AlertShown,
    InfoPageCreated,
    InfoPageSaved,
    InfoPageStageSaved,
    InfoPageTextSaved,
    ArticleCreated,
    ArticleSaved,
    ArticleStatusSaved,
    JobPosted,
    JobStatusSaved,
    SettingsSaved,
    SettingsReset,
    EmailChangeSent,
    OtherSessionsEnded,
    UserSaved,
    PasswordResetSent,
}

impl Flash {
    const ALL: [Flash; 93] = [
        Flash::ContactSent,
        Flash::PasswordReset,
        Flash::DemoLoaded,
        Flash::DemoRemoved,
        Flash::PasswordChanged,
        Flash::EmailVerificationSent,
        Flash::RoleSaved,
        Flash::UserRoleChanged,
        Flash::UserActivated,
        Flash::UserDeactivated,
        Flash::CategoryCreated,
        Flash::CategorySaved,
        Flash::CategoryHidden,
        Flash::CategoryShown,
        Flash::LocationCreated,
        Flash::LocationSaved,
        Flash::LocationHidden,
        Flash::LocationShown,
        Flash::LocationDeleted,
        Flash::LocationsCreated,
        Flash::LocationsCreatedSomeExisted,
        Flash::ProviderVerified,
        Flash::ProviderUnverified,
        Flash::ProviderAccountAssigned,
        Flash::ProviderAccountUnlinked,
        Flash::ProviderActivated,
        Flash::ProviderDeactivated,
        Flash::ProviderCreated,
        Flash::ProviderSaved,
        Flash::ReviewSent,
        Flash::ReviewReplied,
        Flash::SponsoredRemoved,
        Flash::SponsoredAdded,
        Flash::ContractDeleted,
        Flash::ContractCreated,
        Flash::ContractSaved,
        Flash::PartnerAccountAssigned,
        Flash::PartnerDeactivated,
        Flash::PartnerActivated,
        Flash::PartnerSaved,
        Flash::PartnerCreated,
        Flash::ProductHidden,
        Flash::ProductShown,
        Flash::ProductDeleted,
        Flash::ServiceCreated,
        Flash::ServiceSaved,
        Flash::ServiceHidden,
        Flash::ServiceShown,
        Flash::ServiceDeleted,
        Flash::ImageRemoved,
        Flash::InquiryStatusSaved,
        Flash::ReviewHidden,
        Flash::ReviewShown,
        Flash::ProfileSaved,
        Flash::ProductCreated,
        Flash::ProductSaved,
        Flash::PriceRecorded,
        Flash::PriceDeleted,
        Flash::CommodityCreated,
        Flash::CommoditySaved,
        Flash::CommodityHidden,
        Flash::CommodityShown,
        Flash::SectorCreated,
        Flash::SectorSaved,
        Flash::SectorHidden,
        Flash::SectorShown,
        Flash::AlertKindCreated,
        Flash::AlertKindSaved,
        Flash::AlertKindHidden,
        Flash::AlertKindShown,
        Flash::CropCreated,
        Flash::CropSaved,
        Flash::CropHidden,
        Flash::CropShown,
        Flash::AlertCreated,
        Flash::AlertSaved,
        Flash::AlertHidden,
        Flash::AlertShown,
        Flash::InfoPageCreated,
        Flash::InfoPageSaved,
        Flash::InfoPageStageSaved,
        Flash::InfoPageTextSaved,
        Flash::ArticleCreated,
        Flash::ArticleSaved,
        Flash::ArticleStatusSaved,
        Flash::JobPosted,
        Flash::JobStatusSaved,
        Flash::SettingsSaved,
        Flash::SettingsReset,
        Flash::EmailChangeSent,
        Flash::OtherSessionsEnded,
        Flash::UserSaved,
        Flash::PasswordResetSent,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Flash::ContactSent => "contact_sent",
            Flash::PasswordReset => "password_reset",
            Flash::DemoLoaded => "demo_loaded",
            Flash::DemoRemoved => "demo_removed",
            Flash::PasswordChanged => "password_changed",
            Flash::EmailVerificationSent => "email_verification_sent",
            Flash::RoleSaved => "role_saved",
            Flash::UserRoleChanged => "user_role_changed",
            Flash::UserActivated => "user_activated",
            Flash::UserDeactivated => "user_deactivated",
            Flash::CategoryCreated => "category_created",
            Flash::CategorySaved => "category_saved",
            Flash::CategoryHidden => "category_hidden",
            Flash::CategoryShown => "category_shown",
            Flash::LocationCreated => "location_created",
            Flash::LocationSaved => "location_saved",
            Flash::LocationHidden => "location_hidden",
            Flash::LocationShown => "location_shown",
            Flash::LocationDeleted => "location_deleted",
            Flash::LocationsCreated => "locations_created",
            Flash::LocationsCreatedSomeExisted => "locations_created_some_existed",
            Flash::ProviderVerified => "provider_verified",
            Flash::ProviderUnverified => "provider_unverified",
            Flash::ProviderAccountAssigned => "provider_account_assigned",
            Flash::ProviderAccountUnlinked => "provider_account_unlinked",
            Flash::ProviderActivated => "provider_activated",
            Flash::ProviderDeactivated => "provider_deactivated",
            Flash::ProviderCreated => "provider_created",
            Flash::ProviderSaved => "provider_saved",
            Flash::ReviewSent => "review_sent",
            Flash::ReviewReplied => "review_replied",
            Flash::SponsoredRemoved => "sponsored_removed",
            Flash::SponsoredAdded => "sponsored_added",
            Flash::ContractDeleted => "contract_deleted",
            Flash::ContractCreated => "contract_created",
            Flash::ContractSaved => "contract_saved",
            Flash::PartnerAccountAssigned => "partner_account_assigned",
            Flash::PartnerDeactivated => "partner_deactivated",
            Flash::PartnerActivated => "partner_activated",
            Flash::PartnerSaved => "partner_saved",
            Flash::PartnerCreated => "partner_created",
            Flash::ProductHidden => "product_hidden",
            Flash::ProductShown => "product_shown",
            Flash::ProductDeleted => "product_deleted",
            Flash::ServiceCreated => "service_created",
            Flash::ServiceSaved => "service_saved",
            Flash::ServiceHidden => "service_hidden",
            Flash::ServiceShown => "service_shown",
            Flash::ServiceDeleted => "service_deleted",
            Flash::ImageRemoved => "image_removed",
            Flash::InquiryStatusSaved => "inquiry_status_saved",
            Flash::ReviewHidden => "review_hidden",
            Flash::ReviewShown => "review_shown",
            Flash::ProfileSaved => "profile_saved",
            Flash::ProductCreated => "product_created",
            Flash::ProductSaved => "product_saved",
            Flash::PriceRecorded => "price_recorded",
            Flash::PriceDeleted => "price_deleted",
            Flash::CommodityCreated => "commodity_created",
            Flash::CommoditySaved => "commodity_saved",
            Flash::CommodityHidden => "commodity_hidden",
            Flash::CommodityShown => "commodity_shown",
            Flash::SectorCreated => "sector_created",
            Flash::SectorSaved => "sector_saved",
            Flash::SectorHidden => "sector_hidden",
            Flash::SectorShown => "sector_shown",
            Flash::AlertKindCreated => "alert_kind_created",
            Flash::AlertKindSaved => "alert_kind_saved",
            Flash::AlertKindHidden => "alert_kind_hidden",
            Flash::AlertKindShown => "alert_kind_shown",
            Flash::CropCreated => "crop_created",
            Flash::CropSaved => "crop_saved",
            Flash::CropHidden => "crop_hidden",
            Flash::CropShown => "crop_shown",
            Flash::AlertCreated => "alert_created",
            Flash::AlertSaved => "alert_saved",
            Flash::AlertHidden => "alert_hidden",
            Flash::AlertShown => "alert_shown",
            Flash::InfoPageCreated => "info_page_created",
            Flash::InfoPageSaved => "info_page_saved",
            Flash::InfoPageStageSaved => "info_page_stage_saved",
            Flash::InfoPageTextSaved => "info_page_text_saved",
            Flash::ArticleCreated => "article_created",
            Flash::ArticleSaved => "article_saved",
            Flash::ArticleStatusSaved => "article_status_saved",
            Flash::JobPosted => "job_posted",
            Flash::JobStatusSaved => "job_status_saved",
            Flash::SettingsSaved => "settings_saved",
            Flash::SettingsReset => "settings_reset",
            Flash::EmailChangeSent => "email_change_sent",
            Flash::OtherSessionsEnded => "other_sessions_ended",
            Flash::UserSaved => "user_saved",
            Flash::PasswordResetSent => "password_reset_sent",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == value)
    }

    /// Adds the cookie to a redirect. Not `Secure`: it carries no secret, and
    /// it must also work on plain-HTTP development servers.
    pub(crate) fn set_on(self, response: &mut Response) {
        let cookie = format!(
            "{FLASH_COOKIE}={}; Path=/; Max-Age={FLASH_MAX_AGE_SECS}; HttpOnly; SameSite=Lax",
            self.as_str()
        );
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
}

/// The flash left for this request, if any. Call `clear_on` on the page's
/// response so it shows once.
pub(crate) struct TakeFlash(pub Option<Flash>);

impl TakeFlash {
    pub(crate) fn clear_on(&self, response: &mut Response) {
        if self.0.is_some() {
            response.headers_mut().append(
                header::SET_COOKIE,
                HeaderValue::from_static("flash=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"),
            );
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for TakeFlash {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            request_cookie(&parts.headers, FLASH_COOKIE).and_then(Flash::parse),
        ))
    }
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::*;

    fn headers(cookie: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(cookie) {
            h.insert(header::COOKIE, v);
        }
        h
    }

    #[test]
    fn cookies_are_found_by_exact_name_only() {
        let h = headers("theme=dark; auth_token=abc.def; xflash=1; flash=");
        assert_eq!(request_cookie(&h, "auth_token"), Some("abc.def"));
        assert_eq!(request_cookie(&h, "flash"), None, "empty is absent");
    }

    #[test]
    fn a_flash_round_trips_and_clears() {
        let mut res = ().into_response();
        Flash::ContactSent.set_on(&mut res);
        let set = res.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap_or_default();
        assert!(set.starts_with("flash=contact_sent;") && set.contains("HttpOnly"));

        let taken = TakeFlash(
            request_cookie(&headers("flash=contact_sent"), FLASH_COOKIE).and_then(Flash::parse),
        );
        assert_eq!(taken.0, Some(Flash::ContactSent));
        let mut page = ().into_response();
        taken.clear_on(&mut page);
        assert!(page.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap_or_default()
            .contains("Max-Age=0"));
        // A forged value is ignored.
        assert_eq!(Flash::parse("<script>"), None);
        for flash in Flash::ALL {
            assert_eq!(Flash::parse(flash.as_str()), Some(flash));
        }
    }
}
