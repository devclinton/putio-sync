//! `[notifications.smtp]`: the email notification channel (feature 030). Validation,
//! defaults and password masking live here; sending is in `putio-sync-notify`.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::events::EventType;
pub use crate::hooks::MASK;

/// Events sent when `events` is not set: the same as the bundled notifiers
pub const DEFAULT_EVENTS: [&str; 7] = [
    "download.finished",
    "download.failed",
    "transfer.failed",
    "transfer.stuck",
    "sync.completed",
    "storage.low",
    "doctor.problem",
];

/// How the connection to the mail server is protected
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpSecurity {
    /// Plain connection upgraded with STARTTLS, which must succeed (port 587)
    #[default]
    Starttls,
    /// TLS from the first byte (port 465)
    Tls,
    /// No encryption, for a relay on the LAN; no login is allowed (port 25)
    None,
}

impl SmtpSecurity {
    /// The usual port for this kind of connection
    pub fn default_port(self) -> u16 {
        match self {
            SmtpSecurity::Starttls => 587,
            SmtpSecurity::Tls => 465,
            SmtpSecurity::None => 25,
        }
    }
}

fn default_events() -> Vec<String> {
    DEFAULT_EVENTS.iter().map(|s| s.to_string()).collect()
}

fn default_group_minutes() -> u32 {
    5
}

/// The email channel's settings
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmtpConfig {
    /// Send email
    pub enabled: bool,
    /// Mail server host name
    pub host: String,
    /// Mail server port; the usual one for `security` when unset
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// `starttls`, `tls` or `none`
    pub security: SmtpSecurity,
    /// Login name; empty sends no login
    pub username: String,
    /// Login password, shown as [`MASK`]
    pub password: String,
    /// Sender, `name@example.com` or `Name <name@example.com>`
    pub from: String,
    /// Recipients
    pub to: Vec<String>,
    /// Event types to send
    pub events: Vec<String>,
    /// Later events of one type within this time are sent as one summary; 0 sends each
    pub group_minutes: u32,
    /// Hours with no email, as `"22:00-07:00"` in the daemon's local time (set `TZ` in
    /// Docker, otherwise UTC); may run past midnight. Email from those hours is held and sent as one summary when they end.
    /// Empty (the default) holds nothing.
    pub quiet_hours: String,
}

impl Default for SmtpConfig {
    fn default() -> Self {
        SmtpConfig {
            enabled: false,
            host: String::new(),
            port: None,
            security: SmtpSecurity::default(),
            username: String::new(),
            password: String::new(),
            from: String::new(),
            to: Vec::new(),
            events: default_events(),
            group_minutes: default_group_minutes(),
            quiet_hours: String::new(),
        }
    }
}

impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("enabled", &self.enabled)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("username", &self.username)
            .field(
                "password",
                &if self.password.is_empty() {
                    "<unset>"
                } else {
                    "<set>"
                },
            )
            .field("from", &self.from)
            .field("to", &self.to)
            .field("events", &self.events)
            .field("group_minutes", &self.group_minutes)
            .field("quiet_hours", &self.quiet_hours)
            .finish()
    }
}

/// `text` looks like `local@domain` or `Name <local@domain>`. The sender checks it fully.
pub fn is_address(text: &str) -> bool {
    let text = text.trim();
    let addr = match (text.rfind('<'), text.strip_suffix('>')) {
        (Some(open), Some(inner)) => &inner[open + 1..],
        (None, None) => text,
        _ => return false,
    };
    match addr.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.is_empty()
                && !domain.contains('@')
                && (domain.contains('.') || domain == "localhost")
                && !addr.chars().any(|c| c.is_whitespace() || c == ',')
        }
        None => false,
    }
}

impl SmtpConfig {
    /// Whether nothing was set, so the section can be left out of the file
    pub fn is_default(&self) -> bool {
        *self == SmtpConfig::default()
    }

    /// The start and end of the quiet hours; `None` when unset or not two different
    /// `HH:MM` times
    pub fn quiet_range(&self) -> Option<(chrono::NaiveTime, chrono::NaiveTime)> {
        let (start, end) = self.quiet_hours.split_once('-')?;
        let time = |text: &str| chrono::NaiveTime::parse_from_str(text.trim(), "%H:%M").ok();
        let (start, end) = (time(start)?, time(end)?);
        (start != end).then_some((start, end))
    }

    /// Whether `now` (local time) is inside the quiet hours. The start is quiet, the end
    /// is not; a range that ends before it starts runs past midnight.
    pub fn is_quiet(&self, now: chrono::NaiveTime) -> bool {
        match self.quiet_range() {
            Some((start, end)) if start < end => start <= now && now < end,
            Some((start, end)) => now >= start || now < end,
            None => false,
        }
    }

    /// The port to connect to
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(self.security.default_port())
    }

    /// The configured event types; unknown names are skipped
    pub fn event_types(&self) -> Vec<EventType> {
        self.events.iter().filter_map(|e| e.parse().ok()).collect()
    }

    /// Check the settings. Only an enabled channel needs a server and addresses; event
    /// names and the login rule are always checked. Errors name the field.
    pub fn validate(&self) -> CoreResult<()> {
        let bad = |field: &str, why: &str| {
            Err(CoreError::ConfigError(format!(
                "notifications.smtp.{field}: {why}"
            )))
        };
        for name in &self.events {
            if name.parse::<EventType>().is_err() {
                return bad("events", &format!("unknown event \"{name}\""));
            }
        }
        if self.security == SmtpSecurity::None && !self.username.trim().is_empty() {
            return bad(
                "username",
                "a login needs security \"starttls\" or \"tls\"; it is never sent unencrypted",
            );
        }
        if self.port == Some(0) {
            return bad("port", "must be 1 to 65535");
        }
        if !self.quiet_hours.trim().is_empty() && self.quiet_range().is_none() {
            return bad(
                "quiet_hours",
                "two different times are needed, such as \"22:00-07:00\"; leave it empty for none",
            );
        }
        if !self.enabled {
            return Ok(());
        }
        let host = self.host.trim();
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == '/') {
            return bad(
                "host",
                "a mail server name such as smtp.example.com is needed",
            );
        }
        if !is_address(&self.from) {
            return bad(
                "from",
                "a sender address such as putio-sync@example.com is needed",
            );
        }
        if self.to.is_empty() {
            return bad("to", "at least one recipient is needed");
        }
        if let Some(to) = self.to.iter().find(|a| !is_address(a)) {
            return bad("to", &format!("\"{to}\" is not an email address"));
        }
        Ok(())
    }

    /// A copy with the password replaced by [`MASK`] when set
    pub fn masked(&self) -> Self {
        let mut c = self.clone();
        if !c.password.is_empty() {
            c.password = MASK.to_string();
        }
        c
    }

    /// Put the stored password back where `self` carries [`MASK`], only when the server
    /// (host and port) is the stored one. Otherwise the mask stays, so it never reaches
    /// another server; use [`Self::try_unmasked`] to refuse instead.
    pub fn unmasked(self, current: &SmtpConfig) -> Self {
        match self.clone().try_unmasked(current) {
            Ok(done) => done,
            Err(_) => self,
        }
    }

    /// Like [`Self::unmasked`], but a masked password with a changed server is an error
    pub fn try_unmasked(mut self, current: &SmtpConfig) -> Result<Self, String> {
        if self.password == MASK && !current.password.is_empty() {
            let same = self.host.trim().eq_ignore_ascii_case(current.host.trim())
                && self.port() == current.port();
            if !same {
                return Err(crate::hooks::retype_message("password"));
            }
            self.password = current.password.clone();
        } else if self.password == MASK {
            self.password = String::new();
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> SmtpConfig {
        SmtpConfig {
            enabled: true,
            host: "smtp.example.com".to_string(),
            from: "putio-sync <nas@example.com>".to_string(),
            to: vec!["me@example.com".to_string()],
            ..SmtpConfig::default()
        }
    }

    #[test]
    fn defaults_read_from_an_empty_section() {
        let c: SmtpConfig = toml::from_str("").unwrap();
        assert!(c.is_default());
        assert_eq!(c.port(), 587);
        assert_eq!(c.events, DEFAULT_EVENTS.to_vec());
        assert_eq!(c.group_minutes, 5);
        let tls: SmtpConfig = toml::from_str("security = \"tls\"").unwrap();
        assert_eq!(tls.port(), 465);
        c.validate().unwrap();
        ready().validate().unwrap();
    }

    #[test]
    fn bad_settings_name_the_field() {
        let cases: Vec<(SmtpConfig, &str)> = vec![
            (
                SmtpConfig {
                    host: String::new(),
                    ..ready()
                },
                "smtp.host",
            ),
            (
                SmtpConfig {
                    from: "nas".to_string(),
                    ..ready()
                },
                "smtp.from",
            ),
            (
                SmtpConfig {
                    to: vec![],
                    ..ready()
                },
                "smtp.to",
            ),
            (
                SmtpConfig {
                    to: vec!["a@example.com, b@example.com".to_string()],
                    ..ready()
                },
                "smtp.to",
            ),
            (
                SmtpConfig {
                    events: vec!["download.done".to_string()],
                    ..SmtpConfig::default()
                },
                "smtp.events",
            ),
            (
                SmtpConfig {
                    security: SmtpSecurity::None,
                    username: "me".to_string(),
                    ..ready()
                },
                "smtp.username",
            ),
        ];
        for (config, field) in cases {
            let e = config.validate().unwrap_err().to_string();
            assert!(e.contains(field), "{field}: {e}");
        }
    }

    #[test]
    fn addresses() {
        for ok in [
            "a@b.co",
            "Name <a@b.co>",
            "\"N, M\" <a@b.co>",
            "me@localhost",
        ] {
            assert!(is_address(ok), "{ok}");
        }
        for bad in [
            "", "a", "a@", "@b.co", "a@b", "a b@c.de", "<a@b.co", "a@b.co>",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn the_password_is_masked_and_kept() {
        let stored = SmtpConfig {
            password: "hunter2-smtp".to_string(),
            ..ready()
        };
        let shown = stored.masked();
        assert_eq!(shown.password, MASK);
        assert!(!format!("{stored:?}").contains("hunter2"));
        assert_eq!(shown.clone().unmasked(&stored), stored);
        let changed = SmtpConfig {
            password: "new".to_string(),
            ..shown
        };
        assert_eq!(changed.unmasked(&stored).password, "new");
        assert_eq!(SmtpConfig::default().masked().password, "");
    }

    #[test]
    fn a_masked_password_only_follows_the_same_server() {
        let stored = SmtpConfig {
            host: "smtp.example.com".to_string(),
            password: "hunter2".to_string(),
            ..ready()
        };
        let shown = stored.masked();
        let moved = SmtpConfig {
            host: "mail.evil.test".to_string(),
            ..shown.clone()
        };
        let e = moved.clone().try_unmasked(&stored).unwrap_err();
        assert!(e.contains("Type the password again"), "{e}");
        // The lenient form never swaps the secret in
        assert_eq!(moved.unmasked(&stored).password, MASK);
        let other_port = SmtpConfig {
            port: Some(2525),
            ..shown.clone()
        };
        assert!(other_port.try_unmasked(&stored).is_err());
        // Same server in another letter case, and a typed password, are fine
        let same = SmtpConfig {
            host: "SMTP.example.com".to_string(),
            ..shown.clone()
        };
        assert_eq!(same.try_unmasked(&stored).unwrap().password, "hunter2");
        let typed = SmtpConfig {
            host: "mail.evil.test".to_string(),
            password: "mine".to_string(),
            ..shown
        };
        assert_eq!(typed.try_unmasked(&stored).unwrap().password, "mine");
    }

    fn at(h: u32, m: u32) -> chrono::NaiveTime {
        chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn no_quiet_hours_by_default() {
        let c = SmtpConfig::default();
        assert_eq!(c.quiet_hours, "");
        assert!(c.is_default());
        assert!(!c.is_quiet(at(3, 0)));
        // A config written before the setting existed still loads
        let old: SmtpConfig = toml::from_str("group_minutes = 3").unwrap();
        assert_eq!(old.quiet_hours, "");
    }

    #[test]
    fn quiet_hours_over_midnight_hold_the_night_and_end_on_time() {
        let c: SmtpConfig = toml::from_str("quiet_hours = \"22:00-07:00\"").unwrap();
        c.validate().unwrap();
        for quiet in [at(22, 0), at(23, 59), at(0, 0), at(6, 59)] {
            assert!(c.is_quiet(quiet), "{quiet}");
        }
        for loud in [at(7, 0), at(12, 0), at(21, 59)] {
            assert!(!c.is_quiet(loud), "{loud}");
        }
    }

    #[test]
    fn quiet_hours_within_a_day() {
        let c: SmtpConfig = toml::from_str("quiet_hours = \" 13:00 - 14:30 \"").unwrap();
        c.validate().unwrap();
        assert!(c.is_quiet(at(13, 0)));
        assert!(c.is_quiet(at(14, 29)));
        assert!(!c.is_quiet(at(14, 30)));
        assert!(!c.is_quiet(at(12, 59)));
    }

    #[test]
    fn quiet_hours_that_do_not_read_as_two_times_are_refused_and_hold_nothing() {
        for bad in [
            "22:00",
            "22-7",
            "25:00-07:00",
            "22:00-07:60",
            "22:00-22:00",
            "night",
        ] {
            let c = SmtpConfig {
                quiet_hours: bad.to_string(),
                ..SmtpConfig::default()
            };
            let error = c.validate().unwrap_err().to_string();
            assert!(
                error.contains("notifications.smtp.quiet_hours"),
                "{bad}: {error}"
            );
            assert!(!c.is_quiet(at(23, 0)), "{bad}");
        }
    }
}
