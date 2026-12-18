//! The sign-in limit per network address. Reads the process-wide hash count, so the tests that sign in take turns.
mod common;

use std::net::IpAddr;

use common::*;
use ipnet::IpNet;
use takes_server::admin;
use takes_server::auth::{hashes_made, Role};
use takes_server::netaddr::{bucket, bucket_key, client_ip};

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const PASSWORD: &str = "long enough pw";

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn the_client_address_behind_proxies() {
    let t: Vec<IpNet> = vec!["10.0.0.0/8".parse().unwrap()];
    // no trust: the header is ignored, whoever sends it
    assert_eq!(client_ip(ip("203.0.113.7"), Some("1.2.3.4"), &t), ip("203.0.113.7"));
    assert_eq!(client_ip(ip("203.0.113.7"), Some("1.2.3.4"), &[]), ip("203.0.113.7"));
    // a trusted peer: the address it saw
    assert_eq!(client_ip(ip("10.0.0.2"), Some("198.51.100.9"), &t), ip("198.51.100.9"));
    // right-most untrusted entry: a faked left entry does not count, a trusted hop is skipped
    assert_eq!(client_ip(ip("10.0.0.2"), Some("6.6.6.6, 198.51.100.9, 10.0.0.3"), &t), ip("198.51.100.9"));
    // junk entries are skipped; nothing usable (or no header) -> the proxy's own address
    assert_eq!(client_ip(ip("10.0.0.2"), Some("junk"), &t), ip("10.0.0.2"));
    assert_eq!(client_ip(ip("10.0.0.2"), None, &t), ip("10.0.0.2"));
    assert_eq!(client_ip(ip("10.0.0.2"), Some("6.6.6.6, junk"), &t), ip("6.6.6.6"));
    assert_eq!(client_ip(ip("10.0.0.2"), Some("10.0.0.5, 10.0.0.3"), &t), ip("10.0.0.2"));
    // an IPv4 peer written as IPv6 is the same peer
    assert_eq!(client_ip(ip("::ffff:10.0.0.2"), Some("198.51.100.9"), &t), ip("198.51.100.9"));
    assert_eq!(client_ip(ip("::ffff:203.0.113.7"), Some("1.2.3.4"), &t), ip("203.0.113.7"));
    // IPv6 clients behind an IPv6 proxy range
    let t6: Vec<IpNet> = vec!["fd00::/8".parse().unwrap()];
    assert_eq!(client_ip(ip("fd00::2"), Some("2001:db8::5"), &t6), ip("2001:db8::5"));

    assert_eq!(bucket(ip("2001:db8:1:2:aaaa::1")), "2001:db8:1:2::/64".parse::<IpNet>().unwrap());
    assert_eq!(bucket(ip("198.51.100.9")), "198.51.100.9/32".parse::<IpNet>().unwrap());
    assert_eq!(bucket(ip("::ffff:198.51.100.9")), "198.51.100.9/32".parse::<IpNet>().unwrap());
    assert_eq!(bucket_key(ip("2001:db8:1:2:aaaa::1")), "2001:db8:1:2::");
    assert_eq!(bucket_key(ip("2001:db8:1:3::1")), "2001:db8:1:3::");
    assert_eq!(bucket_key(ip("198.51.100.9")), "198.51.100.9");
}

#[test]
fn trusted_proxies_are_read_from_the_environment() {
    use takes_server::Config;
    let base = |extra: Option<&'static str>| {
        move |n: &str| match n {
            "TAKES_DATABASE_URL" => Some("postgres://x".to_string()),
            "TAKES_MEDIA_DIR" => Some("m".to_string()),
            "TAKES_MASTER_KEY" => Some("BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=".to_string()),
            "TAKES_TRUSTED_PROXIES" => extra.map(str::to_string),
            _ => None,
        }
    };
    assert!(Config::from_env(&base(None)).unwrap().trusted_proxies.is_empty());
    let c = Config::from_env(&base(Some("172.16.0.0/12, 192.168.1.5 ,fd00::/8"))).unwrap();
    assert_eq!(c.trusted_proxies.len(), 3);
    assert_eq!(c.trusted_proxies[1], "192.168.1.5/32".parse::<IpNet>().unwrap());
    assert_eq!(c.ip_max_failures, 30);
    let e = Config::from_env(&base(Some("172.16.0.0/12, nope"))).unwrap_err();
    assert!(e.contains("TAKES_TRUSTED_PROXIES") && e.contains("nope"), "{e}");
}

async fn account(t: &TestApp, email: &str) {
    admin::create_user(&t.db, email, "N", Role::Editor, PASSWORD).await.unwrap();
}

async fn sign_in(t: &TestApp, forwarded: Option<&str>, email: &str, password: &str) -> reqwest::StatusCode {
    let mut r = t.http.post(format!("{}/v1/sessions", t.base)).json(&json!({"email": email, "password": password, "device": ""}));
    if let Some(f) = forwarded {
        r = r.header("X-Forwarded-For", f);
    }
    r.send().await.unwrap().status()
}

#[tokio::test]
async fn thirty_wrong_tries_lock_the_address_not_the_emails() {
    let _turn = TURN.lock().await;
    let t = app().await;
    account(&t, "real@x.co").await;
    // 30 wrong tries over 30 different emails (so no email is locked): the address is
    for i in 0..30 {
        let s = sign_in(&t, None, &format!("who{i}@x.co"), "wrong password").await;
        assert_eq!(s, if i < 29 { 401 } else { 429 }, "try {i}");
    }
    let before = hashes_made();
    let (s, body) = t.post(None, "/v1/sessions", json!({"email": "real@x.co", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 429, "{body}");
    assert_eq!(body["error"]["code"], "locked");
    assert_eq!(body["error"]["message"], "Too many tries. Wait 15 minutes and try again.");
    assert_eq!(hashes_made(), before, "a locked address costs no password work");
    // the same answer for an email that does not exist
    assert_eq!(sign_in(&t, None, "ghost@x.co", "x").await, 429);
    // the invite route is held by the same lock
    let (s, _) = t.post(None, "/v1/invites/accept", json!({"token": "nonsense", "name": "X", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 429);
    assert_eq!(hashes_made(), before);
    let minutes: i64 = sqlx::query_scalar("SELECT round(extract(epoch FROM locked_until - now()) / 60)::bigint FROM login_ip_failures")
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!((14..=15).contains(&minutes), "locked for {minutes} minutes");
    let email_locks: i64 = sqlx::query_scalar("SELECT count(*) FROM login_failures WHERE locked_until IS NOT NULL").fetch_one(&t.db).await.unwrap();
    assert_eq!(email_locks, 0, "no email was locked");
    sqlx::query("UPDATE login_ip_failures SET locked_until = now() - interval '1 second'").execute(&t.db).await.unwrap();
    assert_eq!(sign_in(&t, None, "real@x.co", PASSWORD).await, 200);
}

#[tokio::test]
async fn a_success_does_not_clear_the_address_and_old_rows_are_forgotten() {
    let _turn = TURN.lock().await;
    let t = app().await;
    account(&t, "real@x.co").await;
    for i in 0..20 {
        assert_eq!(sign_in(&t, None, &format!("u{i}@x.co"), "wrong password").await, 401);
    }
    // a right sign-in in between does not give the wrong tries back
    assert_eq!(sign_in(&t, None, "real@x.co", PASSWORD).await, 200);
    let n: i32 = sqlx::query_scalar("SELECT failures FROM login_ip_failures").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 20);
    for i in 20..29 {
        assert_eq!(sign_in(&t, None, &format!("u{i}@x.co"), "wrong password").await, 401);
    }
    // the 30th wrong try locks; real and unknown emails get the same answer
    assert_eq!(sign_in(&t, None, "real@x.co", "wrong password").await, 429);
    assert_eq!(sign_in(&t, None, "real@x.co", PASSWORD).await, 429);
    assert_eq!(sign_in(&t, None, "nobody@x.co", PASSWORD).await, 429);
    // rows idle for a day are forgotten
    sqlx::query("INSERT INTO login_ip_failures (ip, failures, last_failed_at) VALUES ('198.51.100.77', 3, now() - interval '2 days')")
        .execute(&t.db)
        .await
        .unwrap();
    sqlx::query("UPDATE login_ip_failures SET locked_until = now() - interval '1 second' WHERE ip = '127.0.0.1'").execute(&t.db).await.unwrap();
    assert_eq!(sign_in(&t, None, "real@x.co", "wrong password").await, 401);
    let old: i64 = sqlx::query_scalar("SELECT count(*) FROM login_ip_failures WHERE ip = '198.51.100.77'").fetch_one(&t.db).await.unwrap();
    assert_eq!(old, 0);
}

#[tokio::test]
async fn a_forwarded_address_counts_only_through_a_trusted_proxy() {
    let _turn = TURN.lock().await;
    let t = app_with(|c| c.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()]).await;
    account(&t, "real@x.co").await;
    for i in 0..30 {
        let s = sign_in(&t, Some("198.51.100.1"), &format!("a{i}@x.co"), "wrong password").await;
        assert_eq!(s, if i < 29 { 401 } else { 429 }, "try {i}");
    }
    assert_eq!(sign_in(&t, Some("198.51.100.1"), "real@x.co", PASSWORD).await, 429);
    // a client faking a left entry does not change whose tries these are
    assert_eq!(sign_in(&t, Some("198.51.100.2, 198.51.100.1"), "real@x.co", PASSWORD).await, 429);
    // another forwarded address is a different person
    assert_eq!(sign_in(&t, Some("198.51.100.2"), "real@x.co", PASSWORD).await, 200);
    let keys: Vec<String> = sqlx::query_scalar("SELECT host(ip) FROM login_ip_failures ORDER BY 1").fetch_all(&t.db).await.unwrap();
    assert_eq!(keys, ["198.51.100.1", "198.51.100.2"]);

    // no trusted proxy: the header changes nothing, the peer address is counted
    let t = app().await;
    account(&t, "real@x.co").await;
    for i in 0..30 {
        sign_in(&t, Some(&format!("198.51.100.{}", i + 10)), &format!("b{i}@x.co"), "wrong password").await;
    }
    assert_eq!(sign_in(&t, Some("198.51.100.200"), "real@x.co", PASSWORD).await, 429);
    let keys: Vec<String> = sqlx::query_scalar("SELECT host(ip) FROM login_ip_failures").fetch_all(&t.db).await.unwrap();
    assert_eq!(keys, ["127.0.0.1"]);
}
