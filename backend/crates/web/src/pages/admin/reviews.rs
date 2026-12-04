//! /admin/reviews: farmers' reviews, newest first, with hide / show.
//!
//! Hiding asks for confirmation and a reason: the row's link reloads the
//! list with `?hide={id}`, which renders that confirmation open (a dialog
//! with JS, an anchored form without). Showing again is one button. The
//! list can be narrowed to one provider (`?provider_id=`, linked from the
//! provider's page); every form keeps the list position.

use application::outputs::{AdminPagedResponse, AdminReviewDto};
use axum::{extract::State, http::StatusCode, response::Response};
use domain::{
    models::admin_list::{LIST_STATE_WAITING, REVIEW_LIST_STATES},
    Error, ErrorCode,
};
use serde::{Deserialize, Serialize};

use crate::{
    app_state::AppState,
    cookies::{Flash, TakeFlash},
    extract::parse_id,
    extract::{ApiForm, ApiPath, ApiQuery},
    middleware::auth::Viewer,
    pages::{
        admin::{
            render_admin, url, AdminTab, ListPosition, ProviderFilter, SearchBox, QUEUE_SORTS,
        },
        forms::reason,
        listing::{parse_opt, Pagination},
        see_other,
    },
};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ListQuery {
    pub page: String,
    pub provider_id: String,
    /// Waiting / shown, the words searched, the order asked.
    pub state: String,
    pub q: String,
    pub sort: String,
    pub from: String,
    pub to: String,
    /// One star rating; "none": no reply yet.
    pub rating: String,
    pub reply: String,
    /// How long it has waited: `stale_3`, `stale_7`.
    pub gap: String,
    /// The review whose hide confirmation is open.
    pub hide: String,
}

#[derive(Serialize)]
pub(crate) struct ReviewRow {
    pub review: AdminReviewDto,
    pub provider_href: String,
    pub hide_href: String,
    pub action: String,
}

/// The hide confirmation open on this render.
#[derive(Serialize)]
pub(crate) struct Confirm {
    pub reviewer: String,
    pub action: String,
}

#[derive(Serialize)]
pub(crate) struct ReviewsPage {
    pub total: i64,
    pub rows: Vec<ReviewRow>,
    pub pagination: Option<Pagination>,
    /// Set when the list is one provider's.
    pub filter: Option<ProviderFilter>,
    pub search: SearchBox,
    /// The waiting / shown chips.
    pub states: Vec<AdminTab>,
    pub position: ListPosition,
    pub confirm: Option<Confirm>,
    pub flash: Option<Flash>,
    /// The `listings.review_suspect_minutes` setting the time signs use,
    /// so their words say the window in force.
    pub suspect_minutes: i64,
}

/// GET /admin/reviews
pub async fn list(
    Viewer(viewer): Viewer,
    flash: TakeFlash,
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Response, Error> {
    let Some(actor) = viewer else {
        return see_other(&url("login", &[])?);
    };
    let position = ListPosition {
        page: q.page,
        provider_id: q.provider_id,
        state: q.state,
        q: q.q,
        sort: q.sort,
        from: q.from,
        to: q.to,
        rating: q.rating,
        reply: q.reply,
        gap: q.gap,
        ..ListPosition::default()
    }
    .checked(REVIEW_LIST_STATES, QUEUE_SORTS);
    let AdminPagedResponse {
        items,
        total,
        page,
        total_pages,
        ..
    } = state
        .usecases
        .admin
        .list_reviews(
            &actor,
            position.page(),
            &position.filter(REVIEW_LIST_STATES),
        )
        .await?;
    let position = ListPosition {
        page: page.to_string(),
        ..position
    };
    let hide = parse_opt::<i32>(&q.hide);
    let mut confirm = None;
    let mut rows = Vec::with_capacity(items.len());
    for review in items {
        let id = review.id.to_string();
        let action = url("admin_review_visibility", &[("id", &id)])?;
        if hide == Some(review.id) && review.is_visible {
            confirm = Some(Confirm {
                reviewer: review.reviewer_name.clone(),
                action: action.clone(),
            });
        }
        rows.push(ReviewRow {
            provider_href: url("admin_provider", &[("id", &review.business_id.to_string())])?,
            hide_href: position.href("admin_reviews", &[("hide", &id)])?,
            action,
            review,
        });
    }
    let waiting = state.usecases.admin.count_waiting_reviews(&actor).await?;
    let path = url("admin_reviews", &[])?;
    let name = rows.first().map(|r| r.review.business_name.clone());
    let provider = position.provider_filter("admin_reviews", name)?;
    let body = ReviewsPage {
        total,
        rows,
        pagination: position.pagination(&path, page, total_pages),
        search: position
            .search_box("admin_reviews")?
            .provider(
                provider.clone(),
                state.locale().text("admin_filter.selected_provider"),
            )
            .picked(
                "rating",
                state.locale().text("admin_pick.rating"),
                state.locale().text("admin_pick.all_ratings"),
                (1..=5)
                    .rev()
                    .map(|n| {
                        (
                            n,
                            state
                                .locale()
                                .text_with("admin_pick.stars", &[("n", &n.to_string())]),
                        )
                    })
                    .collect(),
            )
            .toggled(
                "reply",
                "none",
                state.locale().text("admin_toggle.unanswered"),
            )
            .waiting(state.locale())
            .dated(state.locale())
            .sorted(state.locale(), &position, "admin_sort.newest", QUEUE_SORTS),
        filter: provider,
        states: position.shared_state_chips(
            state.locale(),
            "admin_reviews",
            REVIEW_LIST_STATES,
            Some((LIST_STATE_WAITING, waiting)),
        )?,
        position,
        confirm,
        flash: flash.0,
        suspect_minutes: state
            .usecases
            .settings
            .current()
            .await?
            .review_suspect_minutes(),
    };
    let mut response = render_admin(
        &state,
        &actor,
        &path,
        StatusCode::OK,
        "pages/admin/reviews.html",
        &body,
    )?;
    flash.clear_on(&mut response);
    Ok(response)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct VisibilityForm {
    /// "true" to show, "false" to hide.
    pub is_visible: String,
    pub reason: String,
    pub page: String,
    pub provider_id: String,
    pub state: String,
    pub q: String,
    pub sort: String,
    pub from: String,
    pub to: String,
    pub rating: String,
    pub reply: String,
    pub gap: String,
}

/// POST /admin/reviews/{id}/visibility
pub(crate) async fn change_visibility(
    Viewer(viewer): Viewer,
    State(state): State<AppState>,
    ApiPath(raw_id): ApiPath<String>,
    ApiForm(form): ApiForm<VisibilityForm>,
) -> Result<Response, Error> {
    let Some(actor) = viewer else {
        return see_other(&url("login", &[])?);
    };
    let id = parse_id(&raw_id, ErrorCode::ReviewNotFound)?;
    let show = form.is_visible == "true";
    state
        .usecases
        .admin
        .toggle_review_visible(&actor, id, show, reason(&form.reason))
        .await?;
    let flash = if show {
        Flash::ReviewShown
    } else {
        Flash::ReviewHidden
    };
    ListPosition {
        page: form.page,
        provider_id: form.provider_id,
        state: form.state,
        q: form.q,
        sort: form.sort,
        from: form.from,
        to: form.to,
        rating: form.rating,
        reply: form.reply,
        gap: form.gap,
        ..ListPosition::default()
    }
    .back_to("admin_reviews", flash)
}
