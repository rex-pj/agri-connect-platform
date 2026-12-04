//! /login, /register, /forgot-password, /reset-password: plain forms that
//! post back to themselves (Post/Redirect/Get), on the standalone auth layout.
//!
//! - Signing in starts a browser session (`web::session`) and lands where the
//!   visitor's permissions point.
//! - /login sends a fresh installation to /setup.
//! - Passwords are never echoed back into a re-shown form.

use application::{authz::Actor, info_pages::SIGNUP_CONSENT};
use axum::{extract::State, response::Response, Extension};
use domain::{Error, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::{
    app_state::AppState,
    cookies::{Flash, TakeFlash},
    extract::{ApiForm, ApiQuery},
    middleware::auth::Viewer,
    pages::{
        forms::{confirm_password, is_form_error, FormErrors},
        info::InfoLink,
        see_other,
    },
    routes,
    routes::url,
    session::CookiePolicy,
    shell::{home_area_href, Shell, SupportLines},
    views::{render_page, render_page_status},
};

/// Auth pages have no app frame; the shell only carries the path.
fn bare_shell(state: &AppState, path: &str) -> Shell {
    Shell::without_session(state.locale(), path, None)
}

/// Where a signed-in visitor belongs: the same "my area" as the last tab.
pub(crate) fn landing(actor: Option<&Actor>) -> String {
    home_area_href(actor)
}

/// 303 to the visitor's area with the session the sign-in started in the
/// cookies.
pub async fn signed_in(
    state: &AppState,
    policy: CookiePolicy,
    login: application::outputs::LoginResponse,
    flash: Option<Flash>,
) -> Result<Response, Error> {
    let actor = state.usecases.auth.actor(login.user_id).await?;
    let mut response = see_other(&landing(actor.as_ref()))?;
    policy.set(&mut response, &login.session);
    if let Some(flash) = flash {
        flash.set_on(&mut response);
    }
    Ok(response)
}

/// Re-shows `template` with the error's status, or passes server failures on
/// to the error page.
fn reshow<T: Serialize>(
    state: &AppState,
    path: &str,
    err: Error,
    template: &str,
    page: impl FnOnce(FormErrors) -> T,
) -> Result<Response, Error> {
    if !is_form_error(&err) {
        return Err(err);
    }
    let errors = FormErrors::from_error(state, &err);
    render_page_status(
        state,
        &bare_shell(state, path),
        err.kind().status(),
        template,
        &page(errors),
    )
}

// ── Login ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct LoginForm {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub(crate) struct LoginPage {
    pub email: String,
    pub errors: FormErrors,
    /// Too many wrong passwords: the lockout panel replaces the form.
    pub locked: bool,
    /// Just reset the password (flash from /reset-password).
    pub reset: bool,
    /// Sign-ups are open (`access.registration_open`): the page links there.
    pub registration_open: bool,
}

pub(crate) async fn login_page(
    Viewer(viewer): Viewer,
    flash: TakeFlash,
    State(state): State<AppState>,
) -> Result<Response, Error> {
    if viewer.is_some() {
        return see_other(&landing(viewer.as_ref()));
    }
    if state.usecases.auth.needs_first_admin().await? {
        return see_other(&url("setup", &[])?);
    }
    let registration_open = state.usecases.settings.current().await?.registration_open();
    let page = LoginPage {
        email: String::new(),
        errors: FormErrors::default(),
        locked: false,
        reset: flash.0 == Some(Flash::PasswordReset),
        registration_open,
    };
    let mut response = render_page(
        &state,
        &bare_shell(&state, &url("login", &[])?),
        "pages/login.html",
        &page,
    )?;
    flash.clear_on(&mut response);
    Ok(response)
}

pub async fn login(
    ip: Option<Extension<crate::middleware::client_ip::ClientIp>>,
    State(state): State<AppState>,
    Extension(policy): Extension<CookiePolicy>,
    ApiForm(form): ApiForm<LoginForm>,
) -> Result<Response, Error> {
    let client = crate::middleware::client_ip::client_key(ip.as_deref());
    match state
        .usecases
        .auth
        .login(form.email.clone(), form.password, &client)
        .await
    {
        Ok(login) => signed_in(&state, policy, login, None).await,
        Err(err) => {
            let locked = err.code() == ErrorCode::AccountLocked;
            let registration_open = state.usecases.settings.current().await?.registration_open();
            reshow(
                &state,
                &url("login", &[])?,
                err,
                "pages/login.html",
                |errors| LoginPage {
                    email: form.email,
                    errors,
                    locked,
                    reset: false,
                    registration_open,
                },
            )
        }
    }
}

// ── Register ──────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct RegisterForm {
    pub business_name: String,
    pub business_phone: String,
    pub full_name: String,
    pub email: String,
    /// The terms box: sent only when ticked.
    pub accepted_terms: String,
    #[serde(skip_serializing)]
    pub password: String,
    #[serde(skip_serializing)]
    pub password2: String,
}

#[derive(Serialize)]
pub(crate) struct RegisterPage {
    pub values: RegisterForm,
    pub errors: FormErrors,
    /// Sign-ups are open; closed, the form is replaced by a notice.
    pub open: bool,
    /// Where a would-be provider can ask instead.
    pub support: SupportLines,
    /// The pages a sign-up accepts, while the admin has them on; none: no
    /// box to tick.
    pub consent: Vec<InfoLink>,
}

/// The terms and personal data policy a sign-up accepts, as links.
async fn consent_links(state: &AppState) -> Result<Vec<InfoLink>, Error> {
    let pages = state.usecases.info_page.shown(false).await?;
    let mut links = Vec::new();
    for page in pages
        .into_iter()
        .filter(|p| SIGNUP_CONSENT.contains(&p.code.as_str()))
    {
        links.push(InfoLink {
            href: routes::url("info_page", &[("code", &page.code)])?,
            title: page.title,
            icon: page.icon,
            preview: page.preview,
        });
    }
    Ok(links)
}

pub(crate) async fn register_page(
    Viewer(viewer): Viewer,
    State(state): State<AppState>,
) -> Result<Response, Error> {
    if viewer.is_some() {
        return see_other(&landing(viewer.as_ref()));
    }
    let settings = state.usecases.settings.current().await?;
    let page = RegisterPage {
        values: RegisterForm::default(),
        errors: FormErrors::default(),
        open: settings.registration_open(),
        support: SupportLines::of(&settings),
        consent: consent_links(&state).await?,
    };
    render_page(
        &state,
        &bare_shell(&state, &url("register", &[])?),
        "pages/register.html",
        &page,
    )
}

pub async fn register(
    ip: Option<Extension<crate::middleware::client_ip::ClientIp>>,
    State(state): State<AppState>,
    Extension(policy): Extension<CookiePolicy>,
    ApiForm(form): ApiForm<RegisterForm>,
) -> Result<Response, Error> {
    let result = match confirm_password(&form.password, &form.password2, "password2") {
        Err(e) => Err(e),
        Ok(()) => {
            let full_name = Some(form.full_name.trim().to_owned()).filter(|n| !n.is_empty());
            state
                .usecases
                .auth
                .register(application::inputs::RegisterInput {
                    email: form.email.clone(),
                    password: form.password.clone(),
                    full_name,
                    business_name: form.business_name.clone(),
                    business_phone: form.business_phone.clone(),
                    accepted_terms: !form.accepted_terms.is_empty(),
                    client: crate::middleware::client_ip::client_key(ip.as_deref()),
                })
                .await
        }
    };
    match result {
        Ok(login) => signed_in(&state, policy, login, None).await,
        Err(err) => {
            let settings = state.usecases.settings.current().await?;
            let consent = consent_links(&state).await?;
            reshow(
                &state,
                &url("register", &[])?,
                err,
                "pages/register.html",
                |errors| RegisterPage {
                    values: form,
                    errors,
                    open: settings.registration_open(),
                    support: SupportLines::of(&settings),
                    consent,
                },
            )
        }
    }
}

// ── Forgot password ───────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ForgotForm {
    pub email: String,
}

#[derive(Serialize)]
pub(crate) struct ForgotPage {
    /// The request went through: "check your inbox", whether or not the
    /// address exists (anything else would reveal who has an account).
    pub sent: bool,
}

pub(crate) async fn forgot_page(State(state): State<AppState>) -> Result<Response, Error> {
    render_page(
        &state,
        &bare_shell(&state, &url("forgot_password", &[])?),
        "pages/forgot_password.html",
        &ForgotPage { sent: false },
    )
}

pub async fn forgot(
    State(state): State<AppState>,
    ApiForm(form): ApiForm<ForgotForm>,
) -> Result<Response, Error> {
    state.usecases.auth.forgot_password(form.email).await?;
    render_page(
        &state,
        &bare_shell(&state, &url("forgot_password", &[])?),
        "pages/forgot_password.html",
        &ForgotPage { sent: true },
    )
}

// ── Reset password ────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ResetQuery {
    pub token: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ResetForm {
    pub token: String,
    pub new_password: String,
    pub password2: String,
}

#[derive(Serialize)]
pub(crate) struct ResetPage {
    pub token: String,
    /// No token, or one that is expired or already used.
    pub invalid: bool,
    pub errors: FormErrors,
}

pub(crate) async fn reset_page(
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<ResetQuery>,
) -> Result<Response, Error> {
    let token = q.token.trim().to_owned();
    let page = ResetPage {
        invalid: token.is_empty(),
        token,
        errors: FormErrors::default(),
    };
    render_page(
        &state,
        &bare_shell(&state, &url("reset_password", &[])?),
        "pages/reset_password.html",
        &page,
    )
}

// ── Confirm the email address ─────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct VerifyEmailForm {
    pub token: String,
}

#[derive(Default, Serialize)]
pub(crate) struct VerifyEmailPage {
    pub token: String,
    /// No token, or one that is unknown, already used or run out.
    pub invalid: bool,
    /// The address was just confirmed.
    pub done: bool,
    /// The link moved the account to this address.
    pub moved_to: Option<String>,
    /// Another account took the address since the link was sent.
    pub taken: bool,
}

fn verify_email_view(
    state: &AppState,
    status: axum::http::StatusCode,
    page: &VerifyEmailPage,
) -> Result<Response, Error> {
    render_page_status(
        state,
        &bare_shell(state, &url("verify_email", &[])?),
        status,
        "pages/verify_email.html",
        page,
    )
}

/// GET /verify-email?token=… — the link from the email. It only shows the
/// button: opening a link (a mail scanner does it too) confirms nothing.
pub(crate) async fn verify_email_page(
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<VerifyEmailForm>,
) -> Result<Response, Error> {
    let token = q.token.trim().to_owned();
    let page = VerifyEmailPage {
        invalid: token.is_empty(),
        token,
        ..VerifyEmailPage::default()
    };
    verify_email_view(&state, axum::http::StatusCode::OK, &page)
}

/// POST /verify-email — confirms the address the link was sent to.
pub async fn verify_email(
    State(state): State<AppState>,
    ApiForm(form): ApiForm<VerifyEmailForm>,
) -> Result<Response, Error> {
    match state.usecases.auth.verify_email(&form.token).await {
        Ok(confirmed) => verify_email_view(
            &state,
            axum::http::StatusCode::OK,
            &VerifyEmailPage {
                done: true,
                moved_to: confirmed.moved.then_some(confirmed.email),
                ..VerifyEmailPage::default()
            },
        ),
        Err(err) if err.code() == ErrorCode::EmailVerificationInvalid => verify_email_view(
            &state,
            err.kind().status(),
            &VerifyEmailPage {
                invalid: true,
                ..VerifyEmailPage::default()
            },
        ),
        // The link stays unspent; the account keeps its address.
        Err(err) if err.code() == ErrorCode::EmailTaken => verify_email_view(
            &state,
            err.kind().status(),
            &VerifyEmailPage {
                taken: true,
                ..VerifyEmailPage::default()
            },
        ),
        Err(err) => Err(err),
    }
}

pub async fn reset(
    State(state): State<AppState>,
    ApiForm(form): ApiForm<ResetForm>,
) -> Result<Response, Error> {
    let result = match confirm_password(&form.new_password, &form.password2, "password2") {
        Err(e) => Err(e),
        Ok(()) => {
            state
                .usecases
                .auth
                .reset_password(form.token.clone(), form.new_password)
                .await
        }
    };
    match result {
        Ok(()) => {
            let mut response = see_other(&url("login", &[])?)?;
            Flash::PasswordReset.set_on(&mut response);
            Ok(response)
        }
        Err(err) => {
            let invalid = err.code() == ErrorCode::ResetTokenInvalid;
            reshow(
                &state,
                &url("reset_password", &[])?,
                err,
                "pages/reset_password.html",
                |errors| ResetPage {
                    token: form.token,
                    invalid,
                    errors,
                },
            )
        }
    }
}
