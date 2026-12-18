//! Alone in its test binary: it reads the process-wide count of password hashes, which other tests would move.
mod common;

use common::*;
use takes_server::admin;
use takes_server::auth::{hashes_made, Role};

const PASSWORD: &str = "long enough pw";

#[tokio::test]
async fn an_invite_that_cannot_be_used_is_refused_before_the_password_is_hashed() {
    let t = app().await;
    let accept = |token: String| t.post(None, "/v1/invites/accept", json!({"token": token, "name": "Sara", "password": PASSWORD, "device": ""}));
    let used = admin::create_invite(&t.db, &t.state.cfg, "used@x.co", Role::Editor, None).await.unwrap();
    let used = used.rsplit('/').next().unwrap().to_string();
    assert_eq!(accept(used.clone()).await.0, 200);
    let late = admin::create_invite(&t.db, &t.state.cfg, "late@x.co", Role::Editor, None).await.unwrap();
    let late = late.rsplit('/').next().unwrap().to_string();
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 second' WHERE email = 'late@x.co'").execute(&t.db).await.unwrap();

    let before = hashes_made();
    for token in ["nonsense".to_string(), "0".repeat(43), used, late] {
        let (s, body) = accept(token.clone()).await;
        assert_eq!((s.as_u16(), body["error"]["code"].as_str()), (410, Some("invite_invalid")), "{token}: {body}");
    }
    assert_eq!(hashes_made(), before, "a refused invite still hashed the password");

    // a good one is hashed once, and used once
    let good = admin::create_invite(&t.db, &t.state.cfg, "good@x.co", Role::Editor, None).await.unwrap();
    let good = good.rsplit('/').next().unwrap().to_string();
    assert_eq!(accept(good.clone()).await.0, 200);
    assert_eq!(hashes_made(), before + 1);
    assert_eq!(accept(good).await.0, 410);
}
