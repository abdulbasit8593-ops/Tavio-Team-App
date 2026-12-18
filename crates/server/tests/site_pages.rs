//! The server's own web pages for Google's consent screen (2026-11-15): the home page (`GET /`) names the app and links
//! its privacy policy (`GET /privacy`), which says what the app keeps, where it goes and what its Google Drive access is
//! for. Google's Branding page asks for both links before the app can be published (in "Testing" Google ends the Drive
//! sign-in after 7 days). `TAKES_CONTACT_EMAIL` is the address the privacy page gives for questions.

mod common;

use std::collections::HashMap;

use common::*;
use takes_server::Config;

/// `GET <path>` as text, with no sign-in: (status, content type, body, content security policy, cache control).
async fn page(t: &TestApp, path: &str) -> (StatusCode, String, String, String, String) {
    let res = t.http.get(format!("{}{path}", t.base)).send().await.expect("the server answers");
    let status = res.status();
    let header = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (kind, policy, cache) = (header("content-type"), header("content-security-policy"), header("cache-control"));
    (status, kind, res.text().await.expect("the body"), policy, cache)
}

/// `Config::from_env` with the required three settings plus `extra`.
fn config(extra: &[(&str, &str)]) -> Result<Config, String> {
    let mut vars: HashMap<String, String> = HashMap::from([
        ("TAKES_DATABASE_URL".to_string(), "postgres://u:p@127.0.0.1:1/x".to_string()),
        ("TAKES_MEDIA_DIR".to_string(), "media".to_string()),
        // base64 of 32 zero bytes (made up)
        ("TAKES_MASTER_KEY".to_string(), "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string()),
    ]);
    for (k, v) in extra {
        vars.insert(k.to_string(), v.to_string());
    }
    Config::from_env(&move |name: &str| vars.get(name).cloned())
}

#[test]
fn the_contact_address_is_one_email_or_nothing() {
    assert_eq!(config(&[]).unwrap().contact_email, None);
    assert_eq!(config(&[("TAKES_CONTACT_EMAIL", "   ")]).unwrap().contact_email, None, "a blank value is not set");
    assert_eq!(config(&[("TAKES_CONTACT_EMAIL", " team@example.com ")]).unwrap().contact_email.as_deref(), Some("team@example.com"));
    assert_eq!(config(&[("TAKES_CONTACT_EMAIL", "videos+help@team.example.org")]).unwrap().contact_email.as_deref(), Some("videos+help@team.example.org"));
    let words = "TAKES_CONTACT_EMAIL must be one email address";
    let long = format!("{}@example.com", "a".repeat(250));
    for bad in ["no-at-sign", "two@@example.com", "a@b@example.com", "@example.com", "team@", "team@localhost", "team@.com", "team@example.", "a b@example.com", "x@exa\nmple.com", "<x@example.com>", "x@example.com, y@example.com", long.as_str()] {
        assert_eq!(config(&[("TAKES_CONTACT_EMAIL", bad)]).unwrap_err(), words, "{bad:?}");
    }
}

#[tokio::test]
async fn the_home_page_names_the_app_and_links_its_privacy_policy() {
    let t = app_with(|c| c.public_url = "https://videos.example.org".to_string()).await;
    let (s, kind, html, policy, cache) = page(&t, "/").await;
    assert_eq!(s, StatusCode::OK, "{html}");
    assert!(kind.starts_with("text/html") && kind.contains("utf-8"), "{kind}");
    assert!(html.contains("<title>Tavio Generator</title>") && html.contains("<h1>Tavio Generator</h1>"), "{html}");
    // what the app is, who uses it, and the link Google's Branding page asks for
    assert!(html.contains("Google Drive"), "{html}");
    assert!(html.contains("invite link from their manager"), "{html}");
    assert!(html.contains(r#"<a href="https://videos.example.org/privacy">Privacy policy</a>"#), "{html}");
    // the app's colours, nothing loaded from elsewhere, no script
    for colour in ["#0a0a0a", "#131313", "#d1fe17"] {
        assert!(html.to_lowercase().contains(colour), "{colour}: {html}");
    }
    assert!(!html.contains("<script"), "{html}");
    assert!(policy.contains("default-src 'none'") && policy.contains("script-src 'none'") && policy.contains("frame-ancestors 'none'"), "{policy}");
    assert_eq!(cache, "no-store");
}

#[tokio::test]
async fn the_privacy_page_says_what_is_kept_where_it_goes_and_what_drive_access_is_for() {
    let t = app_with(|c| {
        c.public_url = "https://videos.example.org".to_string();
        c.contact_email = Some("team+privacy@example.org".to_string());
    })
    .await;
    let (s, kind, html, policy, _) = page(&t, "/privacy").await;
    assert_eq!(s, StatusCode::OK, "{html}");
    assert!(kind.starts_with("text/html") && kind.contains("utf-8"), "{kind}");
    assert!(html.contains("<h1>Privacy policy</h1>") && html.contains("Tavio Generator"), "{html}");
    // who uses it and what is kept about them
    assert!(html.contains("invited by the team's managers"), "{html}");
    assert!(html.contains("name and email"), "{html}");
    assert!(html.contains("what each video cost"), "{html}");
    // where it goes: the video services, the team's own Drive, and nowhere else
    assert!(html.contains("Revana") && html.contains("Kie"), "{html}");
    assert!(html.contains("never sold"), "{html}");
    // Google Drive: the drive.file permission, what it is used for, Google's policy, and how to remove the access
    assert!(html.contains("drive.file"), "{html}");
    assert!(html.contains("only the files it creates"), "{html}");
    assert!(html.contains("Google API Services User Data Policy") && html.contains("Limited Use"), "{html}");
    assert!(html.contains(r#"href="https://myaccount.google.com/connections""#), "{html}");
    // the contact, as a mail link
    assert!(html.contains(r#"<a href="mailto:team+privacy@example.org">team+privacy@example.org</a>"#), "{html}");
    // back to the home page; no script, nothing loaded from elsewhere
    assert!(html.contains(r#"href="https://videos.example.org/""#), "{html}");
    assert!(!html.contains("<script"), "{html}");
    assert!(policy.contains("default-src 'none'") && policy.contains("script-src 'none'"), "{policy}");
}

#[tokio::test]
async fn without_a_contact_address_the_privacy_page_sends_people_to_the_administrator() {
    let t = app().await;
    let (s, _, html, _, _) = page(&t, "/privacy").await;
    assert_eq!(s, StatusCode::OK, "{html}");
    assert!(html.contains("Ask the team's administrator"), "{html}");
    assert!(!html.contains("mailto:"), "{html}");
    // a value is escaped even when it was not read through the settings' check
    let t = app_with(|c| c.contact_email = Some("a&b@example.org".to_string())).await;
    let (_, _, html, _, _) = page(&t, "/privacy").await;
    assert!(html.contains("mailto:a&amp;b@example.org") && !html.contains("a&b@"), "{html}");
}
