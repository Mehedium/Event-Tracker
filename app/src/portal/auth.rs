//! Google sign-in for the portal, done once.
//!
//! 1. The browser opens Google's consent page (OAuth "Desktop app" client, PKCE) with a
//!    redirect to a one-shot listener on 127.0.0.1.
//! 2. The code is exchanged for a Google ID token, which Firebase Auth turns into a Firebase
//!    session (`accounts:signInWithIdp`): the same identity the web portal's rules check.
//! 3. Firebase's refresh token goes into Windows Credential Manager. Later starts only
//!    refresh the 1-hour ID token; no browser again.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::settings::PortalSettings;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Account {
    pub email: String,
    pub name: String,
}

impl Session {
    /// The pretend sign-in demo mode uses (no tokens; nothing is ever sent).
    pub fn demo() -> Session {
        Session { account: Account { email: "demo@example.com".into(), name: "Demo".into() }, refresh: String::new(), id_token: String::new(), expires: Instant::now() }
    }
}

impl Account {
    /// What the web portal writes as `enteredBy` / `author`.
    pub fn author(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.clone()
        } else if !self.email.is_empty() {
            self.email.clone()
        } else {
            "Authorized User".into()
        }
    }
}

pub struct Session {
    pub account: Account,
    refresh: String,
    id_token: String,
    expires: Instant,
}

fn http() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).connect_timeout(Duration::from_secs(8)).build().unwrap_or_default()
}

fn target(cfg: &PortalSettings) -> String {
    format!("PMCET:portal:{}", cfg.project_id.trim())
}

fn json_err(v: &Value) -> String {
    v.get("error")
        .and_then(|e| e.get("message").and_then(Value::as_str).or_else(|| e.as_str()))
        .or_else(|| v.get("error_description").and_then(Value::as_str))
        .unwrap_or("unknown error")
        .to_string()
}

/// Whether the error means "no network" (keep the saved sign-in, try later).
pub fn is_offline(e: &str) -> bool {
    e.starts_with("Offline")
}

fn post_json(req: reqwest::blocking::RequestBuilder) -> Result<Value, String> {
    let resp = req.send().map_err(|e| if e.is_connect() || e.is_timeout() { format!("Offline: {e}") } else { e.to_string() })?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    if ok {
        Ok(v)
    } else {
        Err(json_err(&v))
    }
}

impl Session {
    /// The saved sign-in for this project, if any (no network).
    pub fn load(cfg: &PortalSettings) -> Option<Session> {
        #[cfg(windows)]
        {
            let raw = crate::wincred::read(&target(cfg))?;
            let v: Value = serde_json::from_str(&raw).ok()?;
            let refresh = v.get("refresh")?.as_str()?.to_string();
            let account = Account {
                email: v.get("email").and_then(Value::as_str).unwrap_or("").into(),
                name: v.get("name").and_then(Value::as_str).unwrap_or("").into(),
            };
            Some(Session { account, refresh, id_token: String::new(), expires: Instant::now() })
        }
        #[cfg(not(windows))]
        {
            let _ = cfg;
            None
        }
    }

    fn save(&self, cfg: &PortalSettings) {
        #[cfg(windows)]
        {
            let v = serde_json::json!({ "refresh": self.refresh, "email": self.account.email, "name": self.account.name });
            let _ = crate::wincred::write(&target(cfg), &v.to_string());
        }
        #[cfg(not(windows))]
        let _ = cfg;
    }

    pub fn forget(cfg: &PortalSettings) {
        #[cfg(windows)]
        crate::wincred::delete(&target(cfg));
        #[cfg(not(windows))]
        let _ = cfg;
    }

    /// A valid Firebase ID token, refreshed when it is about to expire.
    pub fn id_token(&mut self, cfg: &PortalSettings) -> Result<String, String> {
        if !self.id_token.is_empty() && Instant::now() + Duration::from_secs(120) < self.expires {
            return Ok(self.id_token.clone());
        }
        let url = format!("https://securetoken.googleapis.com/v1/token?key={}", cfg.api_key.trim());
        let v = post_json(http().post(url).form(&[("grant_type", "refresh_token"), ("refresh_token", self.refresh.as_str())]))?;
        self.id_token = v.get("id_token").and_then(Value::as_str).ok_or("no id_token")?.to_string();
        let secs = v.get("expires_in").and_then(|e| e.as_str().and_then(|s| s.parse().ok()).or(e.as_u64())).unwrap_or(3600);
        self.expires = Instant::now() + Duration::from_secs(secs);
        if let Some(r) = v.get("refresh_token").and_then(Value::as_str) {
            if r != self.refresh {
                self.refresh = r.to_string();
                self.save(cfg);
            }
        }
        Ok(self.id_token.clone())
    }

    /// The token was refused: drop the cached one so the next call refreshes.
    pub fn invalidate(&mut self) {
        self.id_token.clear();
    }
}

/// The whole browser sign-in. Blocks until the browser comes back, `cancel` is set, or
/// 3 minutes pass.
pub fn sign_in(cfg: &PortalSettings, cancel: Arc<AtomicBool>) -> Result<Session, String> {
    if !cfg.configured() {
        return Err("Fill in the portal settings first.".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = super::b64url(&super::random_bytes(48));
    let challenge = super::b64url(&Sha256::digest(verifier.as_bytes()));
    let state = super::b64url(&super::random_bytes(16));
    let mut url = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth").map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", cfg.client_id.trim())
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("prompt", "select_account");
    open_browser(url.as_str())?;

    // Wait for the redirect.
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let code = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled.".into());
        }
        if Instant::now() > deadline {
            return Err("Sign-in timed out.".into());
        }
        match listener.accept() {
            Ok((mut sock, _)) => {
                let _ = sock.set_nonblocking(false);
                let _ = sock.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 8192];
                let n = sock.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let q = reqwest::Url::parse(&format!("http://x{path}")).ok();
                let get = |k: &str| q.as_ref().and_then(|u| u.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned()));
                if get("state").is_none() && get("error").is_none() {
                    // favicon or a stray request
                    let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let ok = get("state").as_deref() == Some(state.as_str()) && get("code").is_some();
                let body = if ok { "Signed in. You can close this tab." } else { "Sign-in didn't complete. You can close this tab." };
                let page = format!(
                    "<!doctype html><meta charset=utf-8><title>Event Tracker</title><body style=\"font:15px system-ui;margin:3em;color:#333\">{body}</body>"
                );
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
                if let Some(e) = get("error") {
                    return Err(format!("Google refused the sign-in ({e})."));
                }
                if !ok {
                    return Err("Sign-in didn't complete.".into());
                }
                break get("code").unwrap_or_default();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    };

    // Code → Google ID token.
    let mut form = vec![
        ("code", code.as_str()),
        ("client_id", cfg.client_id.trim()),
        ("redirect_uri", redirect.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", verifier.as_str()),
    ];
    if !cfg.client_secret.trim().is_empty() {
        form.push(("client_secret", cfg.client_secret.trim()));
    }
    let tok = post_json(http().post("https://oauth2.googleapis.com/token").form(&form))?;
    let google_id = tok.get("id_token").and_then(Value::as_str).ok_or("Google sent no ID token.")?;

    // Google ID token → Firebase session.
    let url = format!("https://identitytoolkit.googleapis.com/v1/accounts:signInWithIdp?key={}", cfg.api_key.trim());
    let fb = post_json(http().post(url).json(&serde_json::json!({
        "postBody": format!("id_token={google_id}&providerId=google.com"),
        "requestUri": redirect,
        "returnSecureToken": true,
        "returnIdpCredential": false
    })))?;
    let refresh = fb.get("refreshToken").and_then(Value::as_str).ok_or("Firebase sent no session.")?.to_string();
    let id_token = fb.get("idToken").and_then(Value::as_str).unwrap_or("").to_string();
    let secs: u64 = fb.get("expiresIn").and_then(Value::as_str).and_then(|s| s.parse().ok()).unwrap_or(3600);
    let account = Account {
        email: fb.get("email").and_then(Value::as_str).unwrap_or("").into(),
        name: fb.get("displayName").and_then(Value::as_str).unwrap_or("").into(),
    };
    let s = Session { account, refresh, id_token, expires: Instant::now() + Duration::from_secs(secs) };
    s.save(cfg);
    Ok(s)
}

fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        // rundll32 takes the URL as one argument, so `&` needs no shell quoting.
        std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}
