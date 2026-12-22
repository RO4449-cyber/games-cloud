//! Secret redaction for crash logs and support bundles.
//!
//! Everything that leaves the machine for a cloud AI provider (and every Support
//! Bundle) passes through [`Redactor::redact`] first. It removes:
//! - home directory paths and the account name (`/Users/<name>`, `C:\Users\<name>`,
//!   Wine's `drive_c/users/<name>`), plus the bare account name elsewhere
//! - e-mail addresses
//! - OAuth bearer tokens, API keys (OpenAI, Anthropic, Google, GitHub, Slack, AWS), JWTs
//! - cookies and `key=value` / `"key": "value"` pairs whose key names a secret
//! - Steam IDs
//! - any secret the app itself holds in the keychain (matched literally)

use regex::{Captures, Regex};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// What was removed, by category. Shown in the Crash Doctor's privacy badge.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedactionReport {
    pub counts: BTreeMap<String, usize>,
}

impl RedactionReport {
    pub fn total(&self) -> usize {
        self.counts.values().sum()
    }
    fn add(&mut self, kind: &str, n: usize) {
        if n > 0 {
            *self.counts.entry(kind.to_string()).or_default() += n;
        }
    }
    pub fn merge(&mut self, other: &RedactionReport) {
        for (k, v) in &other.counts {
            self.add(k, *v);
        }
    }
}

/// Account names that identify nobody; they are left alone.
const GENERIC_USERS: &[&str] = &["public", "shared", "default", "default user", "all users", "crossover", "steamuser", "wineuser", "user", "<user>"];

pub struct Redactor {
    users: Vec<String>,
    known: Vec<String>,
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid redaction regex"))
}

impl Redactor {
    /// A redactor for the current machine: knows the account name and home folder.
    pub fn for_this_machine() -> Self {
        let mut users = Vec::new();
        if let Some(home) = dirs::home_dir() {
            if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
                users.push(name.to_string());
            }
        }
        for var in ["USER", "USERNAME", "LOGNAME"] {
            if let Ok(v) = std::env::var(var) {
                users.push(v);
            }
        }
        Self::new(users, Vec::new())
    }

    pub fn new(users: Vec<String>, known_secrets: Vec<String>) -> Self {
        let mut users: Vec<String> = users
            .into_iter()
            .map(|u| u.trim().to_string())
            .filter(|u| u.chars().count() >= 3 && !GENERIC_USERS.contains(&u.to_lowercase().as_str()))
            .collect();
        users.sort_by_key(|u| std::cmp::Reverse(u.len()));
        users.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let mut known: Vec<String> = known_secrets.into_iter().map(|s| s.trim().to_string()).filter(|s| s.len() >= 8).collect();
        known.sort_by_key(|s| std::cmp::Reverse(s.len()));
        Self { users, known }
    }

    /// Also redact these literal values (e.g. the API keys stored in the keychain).
    pub fn with_known_secrets(mut self, secrets: impl IntoIterator<Item = String>) -> Self {
        let extra = Redactor::new(Vec::new(), secrets.into_iter().collect()).known;
        self.known.extend(extra);
        self.known.sort_by_key(|s| std::cmp::Reverse(s.len()));
        self
    }

    pub fn redact(&self, input: &str) -> (String, RedactionReport) {
        let mut rep = RedactionReport::default();
        let mut s = input.to_string();

        // 1. Exact secrets we know about, before any pattern can split them.
        for k in &self.known {
            let n = s.matches(k.as_str()).count();
            if n > 0 {
                s = s.replace(k.as_str(), "<secret>");
                rep.add("secrets", n);
            }
        }

        // 2. Credentials with recognisable shapes.
        static AUTH: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&AUTH, r"(?i)\b(authorization\s*[:=]\s*)(bearer|basic|token)\s+[A-Za-z0-9._~+/=\-]{8,}"), &mut rep, "tokens", |c| {
            format!("{}{} <redacted>", &c[1], &c[2])
        });
        static BEARER: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&BEARER, r"(?i)\bbearer\s+[A-Za-z0-9._~+/=\-]{16,}"), &mut rep, "tokens", |_| "Bearer <redacted>".into());
        static JWT: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&JWT, r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}"), &mut rep, "tokens", |_| "<jwt>".into());
        static KEYS: OnceLock<Regex> = OnceLock::new();
        s = replace_count(
            &s,
            re(
                &KEYS,
                r"\b(?:sk-ant-[A-Za-z0-9_\-]{16,}|sk-(?:proj-|live-|test-)?[A-Za-z0-9_\-]{20,}|AIza[0-9A-Za-z_\-]{30,}|ya29\.[0-9A-Za-z_\-.]{20,}|1//[0-9A-Za-z_\-]{30,}|gh[pousr]_[A-Za-z0-9]{30,}|xox[abpors]-[A-Za-z0-9\-]{10,}|AKIA[0-9A-Z]{16})",
            ),
            &mut rep,
            "apiKeys",
            |_| "<api-key>".into(),
        );

        // 3. Cookies and secret-named settings: keep the name, drop the value.
        static COOKIE: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&COOKIE, r"(?im)^(\s*(?:set-)?cookie\s*[:=]\s*).+$"), &mut rep, "cookies", |c| format!("{}<redacted>", &c[1]));
        static KV: OnceLock<Regex> = OnceLock::new();
        s = replace_count(
            &s,
            re(
                &KV,
                r#"(?i)(["']?\b[\w.\-]*(?:api[_\-]?key|apikey|secret|token|passw(?:or)?d|pwd|auth[_\-]?key|session[_\-]?id|cookie|credential)[\w.\-]*\b["']?\s*[:=]\s*)("[^"\r\n]*"|'[^'\r\n]*'|[^\s,;&}\]]+)"#,
            ),
            &mut rep,
            "secrets",
            |c| {
                let v = &c[2];
                if v.contains("<redacted>") || v.contains("<api-key>") || v.contains("<secret>") || v.contains("<jwt>") || v.len() <= 2 || matches!(v.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "none" | "0" | "1") {
                    return c[0].to_string();
                }
                let q = if v.starts_with('"') { "\"" } else if v.starts_with('\'') { "'" } else { "" };
                format!("{}{q}<redacted>{q}", &c[1])
            },
        );

        // 4. E-mail addresses.
        static EMAIL: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&EMAIL, r"(?i)\b[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,24}\b"), &mut rep, "emails", |_| "<email>".into());

        // 5. Home paths (any account name, not just ours).
        static HOME: OnceLock<Regex> = OnceLock::new();
        s = replace_count(
            &s,
            re(&HOME, r"(?i)((?:\b[A-Z]:|\bdrive_c|\\\\?|/)(?:\\\\|\\|/)?(?:Users|home|Documents and Settings)(?:\\\\|\\|/))([^\\/\r\n:*?<>|]+)"),
            &mut rep,
            "paths",
            |c| {
                let name = c[2].trim_end();
                if GENERIC_USERS.contains(&name.to_lowercase().as_str()) {
                    c[0].to_string()
                } else {
                    format!("{}<user>{}", &c[1], &c[2][name.len()..])
                }
            },
        );
        // `/root/...` on Linux.
        static ROOT: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&ROOT, r"(^|[\s'\x22=(])/root(/|$)"), &mut rep, "paths", |c| format!("{}/<user>{}", &c[1], &c[2]));

        // 6. The account name wherever else it appears (log prefixes, window titles…).
        for u in &self.users {
            let pat = format!(r"(?i)(^|[^A-Za-z0-9]){}([^A-Za-z0-9]|$)", regex::escape(u));
            if let Ok(r) = Regex::new(&pat) {
                // Run twice: adjacent matches share a separator.
                for _ in 0..2 {
                    s = replace_count(&s, &r, &mut rep, "usernames", |c| format!("{}<user>{}", &c[1], &c[2]));
                }
            }
        }

        // 7. SteamID64s identify an account.
        static STEAM: OnceLock<Regex> = OnceLock::new();
        s = replace_count(&s, re(&STEAM, r"\b7656119\d{10}\b"), &mut rep, "accountIds", |_| "<steam-id>".into());

        (s, rep)
    }
}

fn replace_count(s: &str, r: &Regex, rep: &mut RedactionReport, kind: &str, f: impl Fn(&Captures) -> String) -> String {
    let mut n = 0;
    let out = r.replace_all(s, |c: &Captures| {
        let new = f(c);
        if new != c[0] {
            n += 1;
        }
        new
    });
    rep.add(kind, n);
    out.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Redactor {
        Redactor::new(vec!["jdoe".into()], vec!["super-secret-value-123".into()])
    }

    fn red(s: &str) -> String {
        r().redact(s).0
    }

    #[test]
    fn home_paths_on_every_platform() {
        assert_eq!(red("/Users/jdoe/Library/Logs/x.log"), "/Users/<user>/Library/Logs/x.log");
        assert_eq!(red("/home/alice/.wine"), "/home/<user>/.wine");
        assert_eq!(red(r"C:\Users\Bob Smith\AppData\Roaming"), r"C:\Users\<user>\AppData\Roaming");
        assert_eq!(red(r"c:\\users\\bob\\save.dat"), r"c:\\users\\<user>\\save.dat");
        assert_eq!(red("C:/Users/bob/x"), "C:/Users/<user>/x");
        assert_eq!(red("drive_c/users/bob/AppData"), "drive_c/users/<user>/AppData");
        // Generic Wine/Windows accounts identify nobody.
        assert_eq!(red("drive_c/users/crossover/AppData"), "drive_c/users/crossover/AppData");
        assert_eq!(red(r"C:\Users\Public\Documents"), r"C:\Users\Public\Documents");
    }

    #[test]
    fn bare_username_is_removed_but_not_inside_words() {
        let out = red("jdoe started game; user=jdoe; jdoesmith stays");
        assert_eq!(out, "<user> started game; user=<user>; jdoesmith stays");
    }

    #[test]
    fn tokens_and_keys() {
        let s = "Authorization: Bearer ya29.a0AfH6SMBxxxxxxxxxxxxxxxxxxxxxx\n\
                 key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123\n\
                 openai sk-proj-ABCDEFGHIJKLMNOPQRSTUVWX12\n\
                 google AIzaSyA1234567890abcdefghijklmnopqrstu\n\
                 gh ghp_abcdefghijklmnopqrstuvwxyz0123456789\n\
                 aws AKIAABCDEFGHIJKLMNOP\n\
                 jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV";
        let (out, rep) = r().redact(s);
        for leak in ["ya29.", "sk-ant-api03", "sk-proj-", "AIzaSy", "ghp_", "AKIA", "eyJhbGci"] {
            assert!(!out.contains(leak), "{leak} leaked:\n{out}");
        }
        assert!(out.contains("Authorization: Bearer <redacted>"));
        assert!(rep.counts["apiKeys"] >= 5, "{rep:?}");
        assert!(rep.counts["tokens"] >= 2, "{rep:?}");
    }

    #[test]
    fn cookies_and_secret_settings_keep_their_names() {
        let s = "Cookie: sid=abc123; theme=dark\npassword=hunter22\n\"api_key\": \"k-123456\",\nAuthToken = 9f8e7d6c5b\nvsync=true\ntoken_count=1";
        let (out, rep) = r().redact(s);
        assert!(out.contains("Cookie: <redacted>"));
        assert!(out.contains("password=<redacted>"));
        assert!(out.contains("\"api_key\": \"<redacted>\""));
        assert!(out.contains("AuthToken = <redacted>"));
        assert!(out.contains("vsync=true"), "non-secret settings survive: {out}");
        assert!(!out.contains("hunter22") && !out.contains("abc123") && !out.contains("9f8e7d6c5b"));
        assert!(rep.counts["cookies"] == 1 && rep.counts["secrets"] >= 3, "{rep:?}");
    }

    #[test]
    fn emails_steam_ids_and_known_secrets() {
        let (out, rep) = r().redact("mail jane.doe+x@example.co.uk steam 76561198012345678 val super-secret-value-123");
        assert_eq!(out, "mail <email> steam <steam-id> val <secret>");
        assert_eq!(rep.total(), 3);
    }

    #[test]
    fn clean_logs_are_untouched() {
        let s = "err:module:import_dll Library d3dcompiler_47.dll not found\nwine: Unhandled page fault at 0x0000000140001234\nexit code 3";
        let (out, rep) = r().redact(s);
        assert_eq!(out, s);
        assert_eq!(rep.total(), 0);
    }

    #[test]
    fn this_machine_account_is_redacted() {
        let home = dirs::home_dir().unwrap();
        let p = home.join("Games/save.dat").to_string_lossy().into_owned();
        let (out, _) = Redactor::for_this_machine().redact(&p);
        let name = home.file_name().unwrap().to_string_lossy().into_owned();
        if !GENERIC_USERS.contains(&name.to_lowercase().as_str()) && name.len() >= 3 {
            assert!(!out.contains(&name), "{out}");
        }
    }
}
