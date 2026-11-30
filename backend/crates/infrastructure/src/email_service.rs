//! `EmailService` adapters. `startup.rs` picks one: SMTP when `SMTP_HOST` is
//! set, otherwise the log fallback, announced with a WARN at startup.

use application::{
    constants::{EMAIL_VERIFICATION_EXPIRY_HOURS, PASSWORD_RESET_EXPIRY_HOURS},
    ports::{EmailService, InquiryNotice, JobNotice},
    settings::SettingsReader,
};
use async_trait::async_trait;
use domain::{models::user::mask_email, Error, Result};
use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use tracing::{error, info, warn};

/// Logs how sending `what` to `to_email` went. The address is masked, in
/// the error text too (a relay's refusal often repeats it): the logs keep no
/// one's full address.
fn log_sent(outcome: std::result::Result<(), String>, to_email: &str, what: &str) {
    let masked = mask_email(to_email);
    match outcome {
        Ok(()) => info!(to = %masked, what, "email sent"),
        Err(e) => {
            let reason = e.replace(to_email, &masked);
            error!(to = %masked, what, error = %reason, "email failed");
        }
    }
}

/// `path` (starting with `/`) on the public origin, without a doubled slash.
fn site_url(app_url: &str, path: &str) -> String {
    format!("{}{path}", app_url.trim_end_matches('/'))
}

fn reset_url(app_url: &str, token: &str) -> String {
    site_url(app_url, &format!("/reset-password?token={token}"))
}

fn verify_url(app_url: &str, token: &str) -> String {
    site_url(app_url, &format!("/verify-email?token={token}"))
}

/// The wording of every email, from the locale file (`[text.email]`), with
/// `{name}` placeholders; `startup.rs` reads it there and passes it in.
#[derive(Debug, Clone)]
pub struct EmailTexts {
    /// Signs every email and ends every subject while the `brand.name`
    /// setting is empty: the deployment's `SITE_NAME`.
    pub site_name: String,
    /// `{site}`.
    pub reset_subject: String,
    /// `{url}`, `{hours}`, `{site}`.
    pub reset_body: String,
    /// `{site}`.
    pub verify_subject: String,
    /// `{url}`, `{hours}`, `{site}`.
    pub verify_body: String,
    /// `{site}`.
    pub change_subject: String,
    /// `{url}`, `{hours}`, `{site}`: the link that moves an account here.
    pub change_body: String,
    /// `{site}`.
    pub changed_subject: String,
    /// `{email}` (masked), `{support}`, `{site}`: told to the former address.
    pub changed_body: String,
    /// `{contact}`: the line `{support}` becomes when a help line is set.
    pub changed_support: String,
    /// `{site}`.
    pub inquiry_subject: String,
    /// `{business}`, `{name}`, `{phone}`, `{topic}`, `{note}`, `{inbox}`,
    /// `{site}`.
    pub inquiry_body: String,
    /// `{site}`.
    pub job_subject: String,
    /// `{business}`, `{category}`, `{area}`, `{description}`, `{name}`,
    /// `{phone}`, `{jobs}`, `{site}`.
    pub job_body: String,
    /// `{note}`: the line `{note}` becomes when the farmer left one.
    pub inquiry_note: String,
}

/// `template` with each `{name}` replaced by its value.
fn fill(template: &str, params: &[(&str, &str)]) -> String {
    params
        .iter()
        .fold(template.to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
}

/// The provider's "new inquiry" email. Plain text: the farmer's name, topic
/// and note are shown as typed, never interpreted.
fn inquiry_body(texts: &EmailTexts, site: &str, app_url: &str, n: &InquiryNotice) -> String {
    let note = n
        .note
        .as_deref()
        .map(|note| fill(&texts.inquiry_note, &[("note", note)]))
        .unwrap_or_default();
    fill(
        &texts.inquiry_body,
        &[
            ("business", &n.business_name),
            ("name", &n.requester_name),
            ("phone", &n.requester_phone),
            ("topic", &n.topic),
            ("note", &note),
            ("inbox", &site_url(app_url, &n.inbox_path)),
            ("site", site),
        ],
    )
}

/// The provider's "a job near you" email. Plain text: the farmer's name and
/// description are shown as typed, never interpreted. No area: blank.
fn job_body(texts: &EmailTexts, site: &str, app_url: &str, n: &JobNotice) -> String {
    fill(
        &texts.job_body,
        &[
            ("business", &n.business_name),
            ("category", &n.category),
            ("area", n.area.as_deref().unwrap_or_default()),
            ("description", &n.description),
            ("name", &n.requester_name),
            ("phone", &n.requester_phone),
            ("jobs", &site_url(app_url, &n.jobs_path)),
            ("site", site),
        ],
    )
}

pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    /// Both or neither: an unauthenticated relay is allowed for local MTAs.
    pub credentials: Option<(String, String)>,
    pub from: String,
    pub app_url: String,
    pub texts: EmailTexts,
    /// For the `brand.name` an admin chose, read as each email goes out.
    pub settings: SettingsReader,
}

pub struct SmtpEmailService {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    app_url: String,
    texts: EmailTexts,
    settings: SettingsReader,
}

impl SmtpEmailService {
    pub fn new(config: SmtpConfig) -> Result<Self> {
        let from: Mailbox = config
            .from
            .parse()
            .map_err(|e| Error::internal(format!("FROM_EMAIL is not a valid address: {e}")))?;
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)
            .map_err(|e| Error::internal(format!("SMTP_HOST is not usable: {e}")))?
            .port(config.port);
        if let Some((user, pass)) = config.credentials {
            builder = builder.credentials(Credentials::new(user, pass));
        }
        Ok(Self {
            transport: builder.build(),
            from,
            app_url: config.app_url,
            texts: config.texts,
            settings: config.settings,
        })
    }

    /// The name that signs this email: the admin's (`brand.name`, one line
    /// by its rule, so it cannot add a header to the subject), else the
    /// deployment's. An unreadable setting never holds an email back.
    async fn site_name(&self) -> String {
        match self.settings.load().await {
            Ok(settings) => settings.site_name().map(str::to_owned),
            Err(e) => {
                warn!(error = %e, "settings unreadable; the email is signed with SITE_NAME");
                None
            }
        }
        .unwrap_or_else(|| self.texts.site_name.clone())
    }

    /// The signing name and the help lines an admin set (`support.phone`,
    /// `support.email`), joined, for a notice that tells its reader whom to
    /// call; none when neither is set, or the settings are unreadable.
    async fn site_and_support(&self) -> (String, Option<String>) {
        let site = self.site_name().await;
        let contact = match self.settings.load().await {
            Ok(s) => {
                let lines: Vec<&str> = [s.support_phone(), s.support_email()]
                    .into_iter()
                    .flatten()
                    .collect();
                (!lines.is_empty()).then(|| lines.join(", "))
            }
            Err(_) => None,
        };
        (site, contact)
    }

    /// An email whose one link proves an address (`/verify-email`): the
    /// account's own, or the one it moves to. Plain text with no
    /// user-supplied content, as the reset email.
    async fn send_verify_link(
        &self,
        to_email: &str,
        token: &str,
        (subject, body): (&str, &str),
        what: &str,
    ) {
        let url = verify_url(&self.app_url, token);
        let site = self.site_name().await;
        let site = site.as_str();
        let body = fill(
            body,
            &[
                ("url", &url),
                ("hours", &EMAIL_VERIFICATION_EXPIRY_HOURS.to_string()),
                ("site", site),
            ],
        );
        let subject = fill(subject, &[("site", site)]);
        log_sent(self.send(to_email, &subject, body).await, to_email, what);
    }

    async fn send(&self, to: &str, subject: &str, body: String) -> std::result::Result<(), String> {
        let to: Mailbox = to.parse().map_err(|e| format!("bad recipient: {e}"))?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|e| format!("build: {e}"))?;
        self.transport
            .send(message)
            .await
            .map(|_| ())
            .map_err(|e| format!("smtp: {e}"))
    }
}

#[async_trait]
impl EmailService for SmtpEmailService {
    async fn send_password_reset(&self, to_email: &str, token: &str) {
        let url = reset_url(&self.app_url, token);
        let site = self.site_name().await;
        let site = site.as_str();
        // Plain text with no user-supplied content: nothing here can be used to
        // inject markup into the message.
        let body = fill(
            &self.texts.reset_body,
            &[
                ("url", &url),
                ("hours", &PASSWORD_RESET_EXPIRY_HOURS.to_string()),
                ("site", site),
            ],
        );
        let subject = fill(&self.texts.reset_subject, &[("site", site)]);
        log_sent(
            self.send(to_email, &subject, body).await,
            to_email,
            "password-reset",
        );
    }

    async fn send_email_verification(&self, to_email: &str, token: &str) {
        self.send_verify_link(
            to_email,
            token,
            (&self.texts.verify_subject, &self.texts.verify_body),
            "email-confirmation",
        )
        .await;
    }

    async fn send_email_change(&self, to_email: &str, token: &str) {
        self.send_verify_link(
            to_email,
            token,
            (&self.texts.change_subject, &self.texts.change_body),
            "email-change",
        )
        .await;
    }

    async fn send_email_changed(&self, to_email: &str, masked_email: &str) {
        let (site, contact) = self.site_and_support().await;
        let support = contact
            .map(|c| fill(&self.texts.changed_support, &[("contact", &c)]))
            .unwrap_or_default();
        let body = fill(
            &self.texts.changed_body,
            &[
                ("email", masked_email),
                ("support", &support),
                ("site", &site),
            ],
        );
        let subject = fill(&self.texts.changed_subject, &[("site", &site)]);
        log_sent(
            self.send(to_email, &subject, body).await,
            to_email,
            "email-changed",
        );
    }

    async fn send_new_inquiry(&self, to_email: &str, notice: &InquiryNotice) {
        let site = self.site_name().await;
        let body = inquiry_body(&self.texts, &site, &self.app_url, notice);
        let subject = fill(&self.texts.inquiry_subject, &[("site", &site)]);
        log_sent(
            self.send(to_email, &subject, body).await,
            to_email,
            "new-inquiry",
        );
    }

    async fn send_new_job(&self, to_email: &str, notice: &JobNotice) {
        let site = self.site_name().await;
        let body = job_body(&self.texts, &site, &self.app_url, notice);
        let subject = fill(&self.texts.job_subject, &[("site", &site)]);
        log_sent(
            self.send(to_email, &subject, body).await,
            to_email,
            "new-job",
        );
    }
}

/// Development fallback: writes the reset link to the log instead of sending
/// it. Never select it in production; anyone with log access could take over
/// accounts with the links it prints.
pub struct LogEmailService {
    app_url: String,
}

impl LogEmailService {
    pub fn new(app_url: String) -> Self {
        Self { app_url }
    }
}

#[async_trait]
impl EmailService for LogEmailService {
    async fn send_password_reset(&self, to_email: &str, token: &str) {
        warn!(to = %mask_email(to_email), url = %reset_url(&self.app_url, token), "SMTP not configured; password-reset link logged instead of sent");
    }

    async fn send_email_verification(&self, to_email: &str, token: &str) {
        warn!(to = %mask_email(to_email), url = %verify_url(&self.app_url, token), "SMTP not configured; email-confirmation link logged instead of sent");
    }

    async fn send_email_change(&self, to_email: &str, token: &str) {
        warn!(to = %mask_email(to_email), url = %verify_url(&self.app_url, token), "SMTP not configured; email-change link logged instead of sent");
    }

    async fn send_email_changed(&self, to_email: &str, masked_email: &str) {
        warn!(
            to = %mask_email(to_email),
            now = masked_email,
            "SMTP not configured; email-changed notice not sent"
        );
    }

    async fn send_new_inquiry(&self, to_email: &str, notice: &InquiryNotice) {
        // The farmer's phone number stays out of the log.
        warn!(
            to = %mask_email(to_email),
            inbox = %site_url(&self.app_url, &notice.inbox_path),
            "SMTP not configured; new-inquiry email not sent"
        );
    }

    async fn send_new_job(&self, to_email: &str, notice: &JobNotice) {
        // The farmer's phone number stays out of the log.
        warn!(
            to = %mask_email(to_email),
            jobs = %site_url(&self.app_url, &notice.jobs_path),
            "SMTP not configured; new-job email not sent"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{inquiry_body, job_body, reset_url, EmailTexts, InquiryNotice, JobNotice};

    fn texts() -> EmailTexts {
        EmailTexts {
            site_name: "Site".into(),
            reset_subject: "Reset - {site}".into(),
            reset_body: "{url} ({hours} h) {site}".into(),
            verify_subject: "Confirm - {site}".into(),
            verify_body: "{url} ({hours} h) {site}".into(),
            change_subject: "Move - {site}".into(),
            change_body: "{url} ({hours} h) {site}".into(),
            changed_subject: "Moved - {site}".into(),
            changed_body: "Now {email}. {support}{site}".into(),
            changed_support: "Call {contact}. ".into(),
            inquiry_subject: "Call back - {site}".into(),
            inquiry_body:
                "Hi {business}\nName: {name}\nPhone: {phone}\nNeeds: {topic}\n{note}{inbox}\n{site}"
                    .into(),
            inquiry_note: "Note: {note}\n".into(),
            job_subject: "Job - {site}".into(),
            job_body:
                "Hi {business}\n{category} in {area}: {description}\n{name} {phone}\n{jobs}\n{site}"
                    .into(),
        }
    }

    #[test]
    fn the_job_email_has_the_job_who_to_call_and_the_jobs_link() {
        let notice = JobNotice {
            business_name: "Drone Út".into(),
            category: "Phun thuốc".into(),
            area: None,
            description: "3 công lúa".into(),
            requester_name: "Chú Ba".into(),
            requester_phone: "0912345678".into(),
            jobs_path: "/provider/jobs".into(),
        };
        let body = job_body(&texts(), "Nông Kết Nối", "https://agri.vn", &notice);
        assert!(body.contains("Phun thuốc in : 3 công lúa"), "{body}");
        assert!(body.contains("0912345678") && body.contains("https://agri.vn/provider/jobs"));
        assert!(!body.contains('{'), "every placeholder filled: {body}");
    }

    fn notice(note: Option<&str>) -> InquiryNotice {
        InquiryNotice {
            business_name: "Vườn Út Hiền".into(),
            requester_name: "Nguyễn Văn A".into(),
            requester_phone: "0912345678".into(),
            topic: "Múc bùn ao".into(),
            note: note.map(str::to_owned),
            inbox_path: "/provider/inquiries".into(),
        }
    }

    #[test]
    fn the_inquiry_email_has_who_to_call_and_the_inbox_link() {
        let body = inquiry_body(&texts(), "Nông Kết Nối", "https://agri.vn/", &notice(None));
        assert!(body.contains("Nguyễn Văn A") && body.contains("0912345678"));
        assert!(body.contains("Needs: Múc bùn ao"));
        assert!(body.contains("https://agri.vn/provider/inquiries"));
        assert!(!body.contains("Note:"), "no empty note line");
        assert!(
            body.ends_with("\nNông Kết Nối"),
            "signed with the name given: {body}"
        );
        assert!(!body.contains('{'), "every placeholder filled: {body}");

        let noted = inquiry_body(
            &texts(),
            "Nông Kết Nối",
            "https://agri.vn",
            &notice(Some("2 công")),
        );
        assert!(noted.contains("Note: 2 công\n"));
    }

    #[test]
    fn reset_url_does_not_double_the_slash() {
        assert_eq!(
            reset_url("https://a.vn/", "t"),
            "https://a.vn/reset-password?token=t"
        );
        assert_eq!(
            reset_url("https://a.vn", "t"),
            "https://a.vn/reset-password?token=t"
        );
    }
}
