//! Who a page or the JSON API shows providers' phones to, and the daily
//! cap applied to what it draws (`ExploreUseCase::apply_phone_cap`).

use application::{authz::Actor, inputs::PhoneViewer, outputs::ShowsPhone};
use axum::{extract::FromRequestParts, http::request::Parts};
use domain::Error;

use crate::{
    app_state::AppState,
    middleware::{
        auth::Viewer,
        client_ip::{block_key, client_key, ClientIp},
    },
};

/// Who a page shows providers' phones to, for the daily cap
/// (`ExploreUseCase::apply_phone_cap`), resolved once per request: the
/// signed-in account, if any (a stale session cookie is nobody, as for
/// `Viewer`), and the client address with its IPv6 block, hashed.
pub(crate) struct Phones {
    actor: Option<Actor>,
    viewer: PhoneViewer,
}

impl Phones {
    pub fn viewer(&self) -> &PhoneViewer {
        &self.viewer
    }

    /// The signed-in account, as `Viewer` gives it (a page that needs both
    /// takes `Phones` alone).
    pub fn actor(&self) -> Option<&Actor> {
        self.actor.as_ref()
    }
}

impl FromRequestParts<AppState> for Phones {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        let Viewer(actor) = Viewer::from_request_parts(parts, state).await?;
        let ip = parts.extensions.get::<ClientIp>().copied();
        let viewer = state
            .usecases
            .explore
            .phone_viewer(
                actor.as_ref(),
                &client_key(ip.as_ref()),
                block_key(ip.as_ref()).as_deref(),
            )
            .await?;
        Ok(Self { actor, viewer })
    }
}

/// `items` with the phones past the viewer's daily cap left out: what every
/// page that draws a call button (supply cards, a listing's own page) passes
/// its records through, as `rated_services` / `rated_providers` do.
pub(crate) fn capped<T: ShowsPhone>(
    state: &AppState,
    phones: &Phones,
    mut items: Vec<T>,
) -> Vec<T> {
    state
        .usecases
        .explore
        .apply_phone_cap(phones.viewer(), &mut items);
    items
}

/// `capped` for one record: a listing's own page.
pub(crate) fn cap_one<T: ShowsPhone>(state: &AppState, phones: &Phones, item: &mut T) {
    state
        .usecases
        .explore
        .apply_phone_cap(phones.viewer(), std::slice::from_mut(item));
}
