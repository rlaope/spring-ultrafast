//! Mail. Spring: `org.springframework.mail.SimpleMailMessage`, `MailSender`,
//! `MailException`, `javamail.InternetAddressEditor`, `javamail.JavaMailSenderImpl`
//! (lettre SMTP here).

use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};

/// Mail failures. Spring: `MailException` and subclasses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailError {
    /// Spring: `IllegalArgumentException` (bad address, null message).
    #[error("{0}")]
    IllegalArgument(String),
    /// Spring: `MailParseException`.
    #[error("Could not parse mail: {0}")]
    Parse(String),
    /// Spring: `MailAuthenticationException`.
    #[error("Authentication failed: {0}")]
    Authentication(String),
    /// Spring: `MailSendException`.
    #[error("Mail server connection failed: {0}")]
    Send(String),
}

/// Spring: `org.springframework.mail.SimpleMailMessage`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct SimpleMailMessage {
    /// `from`.
    pub from: Option<String>,
    /// `replyTo`.
    pub reply_to: Option<String>,
    /// `to`.
    pub to: Vec<String>,
    /// `cc`.
    pub cc: Vec<String>,
    /// `bcc`.
    pub bcc: Vec<String>,
    /// `sentDate`.
    pub sent_date: Option<DateTime<Utc>>,
    /// `subject`.
    pub subject: Option<String>,
    /// `text`.
    pub text: Option<String>,
}

impl SimpleMailMessage {
    /// Spring: `new SimpleMailMessage()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `new SimpleMailMessage(original)`.
    pub fn from_original(original: Option<&SimpleMailMessage>) -> Result<Self, MailError> {
        original.cloned().ok_or_else(|| {
            MailError::IllegalArgument("'original' message argument must not be null".into())
        })
    }

    /// Spring: `copyTo(target)`: replaces `target`'s set fields, leaving unset ones alone.
    pub fn copy_to(&self, target: Option<&mut SimpleMailMessage>) -> Result<(), MailError> {
        let t = target.ok_or_else(|| {
            MailError::IllegalArgument("The 'target' message argument must not be null".into())
        })?;
        if self.from.is_some() {
            t.from = self.from.clone();
        }
        if self.reply_to.is_some() {
            t.reply_to = self.reply_to.clone();
        }
        if !self.to.is_empty() {
            t.to = self.to.clone();
        }
        if !self.cc.is_empty() {
            t.cc = self.cc.clone();
        }
        if !self.bcc.is_empty() {
            t.bcc = self.bcc.clone();
        }
        if self.sent_date.is_some() {
            t.sent_date = self.sent_date;
        }
        if self.subject.is_some() {
            t.subject = self.subject.clone();
        }
        if self.text.is_some() {
            t.text = self.text.clone();
        }
        Ok(())
    }
}

/// Spring: `InternetAddressEditor#setAsText` + `getAsText`: trims, treats blank as "no
/// address", rejects malformed addresses.
#[derive(Debug, Clone, Default)]
pub struct InternetAddressEditor {
    value: Option<lettre::Address>,
}

impl InternetAddressEditor {
    /// Spring: `new InternetAddressEditor()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `setAsText`.
    pub fn set_as_text(&mut self, text: Option<&str>) -> Result<(), MailError> {
        match text.map(str::trim).filter(|t| !t.is_empty()) {
            None => self.value = None,
            Some(t) => {
                self.value = Some(parse_address(t)?);
            }
        }
        Ok(())
    }

    /// Spring: `getAsText`: empty when no value.
    pub fn get_as_text(&self) -> String {
        self.value
            .as_ref()
            .map(|a| a.to_string())
            .unwrap_or_default()
    }
}

fn parse_address(text: &str) -> Result<lettre::Address, MailError> {
    lettre::Address::from_str(text.trim())
        .map_err(|e| MailError::IllegalArgument(format!("Invalid address '{text}': {e}")))
}

/// Boxed future of a send.
pub type MailFuture<'a> = Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>>;

/// Spring: `org.springframework.mail.MailSender`.
pub trait MailSender: Send + Sync {
    /// Spring: `send(SimpleMailMessage...)`.
    fn send<'a>(&'a self, messages: &'a [SimpleMailMessage]) -> MailFuture<'a>;
}

/// SMTP sender. Spring: `JavaMailSenderImpl` (plain SMTP; STARTTLS needs the `tls` feature).
#[derive(Debug, Clone)]
pub struct SmtpMailSender {
    host: String,
    port: u16,
    credentials: Option<(String, String)>,
    default_from: Option<String>,
    timeout: Duration,
}

impl SmtpMailSender {
    /// Spring: `setHost` + `setPort`.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        SmtpMailSender {
            host: host.into(),
            port,
            credentials: None,
            default_from: None,
            timeout: Duration::from_secs(30),
        }
    }

    /// Spring: `setUsername` + `setPassword`.
    pub fn credentials(mut self, user: impl Into<String>, password: impl Into<String>) -> Self {
        self.credentials = Some((user.into(), password.into()));
        self
    }

    /// Used when a message has no `from`.
    pub fn default_from(mut self, from: impl Into<String>) -> Self {
        self.default_from = Some(from.into());
        self
    }

    /// Spring: `mail.smtp.timeout`.
    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }

    fn build(&self, m: &SimpleMailMessage) -> Result<lettre::Message, MailError> {
        use lettre::message::Mailbox;
        let mailbox = |s: &str| -> Result<Mailbox, MailError> {
            s.trim()
                .parse::<Mailbox>()
                .map_err(|e| MailError::Parse(format!("invalid address '{s}': {e}")))
        };
        let mut b = lettre::Message::builder();
        let from = m
            .from
            .clone()
            .or_else(|| self.default_from.clone())
            .ok_or_else(|| MailError::Parse("message has no 'from' address".into()))?;
        b = b.from(mailbox(&from)?);
        if let Some(r) = &m.reply_to {
            b = b.reply_to(mailbox(r)?);
        }
        for t in &m.to {
            b = b.to(mailbox(t)?);
        }
        for c in &m.cc {
            b = b.cc(mailbox(c)?);
        }
        for c in &m.bcc {
            b = b.bcc(mailbox(c)?);
        }
        if let Some(s) = &m.subject {
            b = b.subject(s.clone());
        }
        if let Some(d) = m.sent_date {
            b = b.date(std::time::SystemTime::from(d));
        }
        b.body(m.text.clone().unwrap_or_default())
            .map_err(|e| MailError::Parse(e.to_string()))
    }

    fn send_blocking(&self, messages: &[SimpleMailMessage]) -> Result<(), MailError> {
        use lettre::Transport;
        let built = messages
            .iter()
            .map(|m| self.build(m))
            .collect::<Result<Vec<_>, _>>()?;
        let mut tb = lettre::SmtpTransport::builder_dangerous(self.host.as_str())
            .port(self.port)
            .timeout(Some(self.timeout));
        if let Some((u, p)) = &self.credentials {
            tb = tb.credentials(lettre::transport::smtp::authentication::Credentials::new(
                u.clone(),
                p.clone(),
            ));
        }
        let transport = tb.build();
        for m in &built {
            transport.send(m).map_err(|e| {
                let text = e.to_string();
                if text.to_ascii_lowercase().contains("auth") {
                    MailError::Authentication(text)
                } else {
                    MailError::Send(text)
                }
            })?;
        }
        Ok(())
    }
}

impl MailSender for SmtpMailSender {
    fn send<'a>(&'a self, messages: &'a [SimpleMailMessage]) -> MailFuture<'a> {
        Box::pin(async move {
            let this = self.clone();
            let msgs = messages.to_vec();
            tokio::task::spawn_blocking(move || this.send_blocking(&msgs))
                .await
                .map_err(|e| MailError::Send(e.to_string()))?
        })
    }
}

/// A sender that records messages (for tests of code that sends mail).
#[derive(Debug, Default, Clone)]
pub struct RecordingMailSender {
    sent: Arc<Mutex<Vec<SimpleMailMessage>>>,
}

impl RecordingMailSender {
    /// Empty recorder.
    pub fn new() -> Self {
        Self::default()
    }
    /// Everything sent so far.
    pub fn sent(&self) -> Vec<SimpleMailMessage> {
        self.sent.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

impl MailSender for RecordingMailSender {
    fn send<'a>(&'a self, messages: &'a [SimpleMailMessage]) -> MailFuture<'a> {
        Box::pin(async move {
            self.sent
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend_from_slice(messages);
            Ok(())
        })
    }
}
