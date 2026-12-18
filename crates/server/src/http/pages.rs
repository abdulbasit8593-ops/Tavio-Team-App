//! The public web pages, for people who have no app yet: an invite link's page (`GET /invite/{token}`: a hello by name,
//! a **Download Tavio Generator** button and the next step), the installer download (`GET /download`), and the home page
//! (`GET /`) and privacy policy (`GET /privacy`) that Google's consent screen links to (its Branding page asks for both
//! before the app can be published). All say "Tavio Generator", use the app's dark colours (design section 7a) and
//! escape every value they show. The invite's token is in the page's own address only: never in the page, and the
//! browser is told not to pass the address on.

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::admin::open_invite;
use crate::auth::token_hash;
use crate::http::invites::{public_url, INVITE_GONE};
use crate::http::resets::{open_reset, RESET_GONE, RESET_HOURS};
use crate::http::updates::{self, Installer};
use crate::AppState;

/// Text made safe to put in a page (`&`, `<`, `>`, `"` and `'` written as entities).
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The app's look: near-black greys, the lime accent with dark text on it, Inter (or the system's font).
const STYLE: &str = ":root{color-scheme:dark}*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px;background:#0a0a0a;color:#eeeeee;\
font:400 14px/1.5 Inter,system-ui,-apple-system,'Segoe UI',Roboto,sans-serif}\
main{width:100%;max-width:440px;background:#131313;border:1px solid #2a2a2a;border-radius:20px;padding:32px}\
main.wide{max-width:720px}\
h1{margin:0 0 20px;font-size:20px;line-height:1.35;font-weight:600}\
h2{margin:28px 0 0;font-size:15px;line-height:1.4;font-weight:600}\
p{margin:16px 0 0;color:#aeaeae}\
ul{margin:12px 0 0;padding-left:20px;color:#aeaeae}\
li{margin:6px 0 0}\
a{color:#d1fe17}\
.button{display:inline-block;background:#d1fe17;color:#0a0a0a;font-size:16px;font-weight:600;text-decoration:none;border-radius:8px;padding:12px 20px}\
.button:hover{background:#dcff52}\
.quiet{margin-top:12px;background:#1c1c1c;color:#eeeeee;border:1px solid #2a2a2a;border-radius:8px;padding:8px 14px;font:inherit;cursor:pointer}\
.quiet:hover{background:#262626}\
a:focus-visible,button:focus-visible{outline:2px solid #d1fe17;outline-offset:2px}";

/// The copy button: it copies the page's own address, read in the browser (so the token never has to be in the page).
const COPY_SCRIPT: &str = "(function(){var b=document.getElementById('copy');if(!b){return;}\
b.addEventListener('click',function(){var say=function(t){b.textContent=t;};\
if(navigator.clipboard&&window.isSecureContext){navigator.clipboard.writeText(location.href).then(function(){say('Copied');},\
function(){say('Copy it from the address bar');});}else{say('Copy it from the address bar');}});})();";

/// A Content-Security-Policy source for exactly this inline text.
fn hash_source(text: &str) -> String {
    format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(Sha256::digest(text.as_bytes())))
}

/// A whole page around `body` (already escaped where it holds values), with the copy script when `script`. Never
/// cached, never framed, nothing loaded from elsewhere, and its address is not passed on as a referrer.
fn page(status: StatusCode, body: &str, script: bool) -> Response {
    page_in(status, false, body, script)
}

/// `page`, in the wide panel when `wide` (a page of reading, like the privacy policy).
fn page_in(status: StatusCode, wide: bool, body: &str, script: bool) -> Response {
    let tail = if script { format!("<script>{COPY_SCRIPT}</script>\n") } else { String::new() };
    let main = if wide { "<main class=\"wide\">" } else { "<main>" };
    let html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"referrer\" content=\"no-referrer\">\n<title>Tavio Generator</title>\n<style>{STYLE}</style>\n</head>\n<body>\n{main}\n{body}\n</main>\n{tail}</body>\n</html>\n"
    );
    let scripts = if script { hash_source(COPY_SCRIPT) } else { "'none'".to_string() };
    let policy = format!(
        "default-src 'none'; style-src {}; script-src {scripts}; img-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        hash_source(STYLE)
    );
    let built = axum::http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::X_FRAME_OPTIONS, "DENY")
        .header(header::CONTENT_SECURITY_POLICY, policy)
        .body(axum::body::Body::from(html));
    match built {
        Ok(r) => r,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// A page with only a sentence under the name.
fn sentence(status: StatusCode, words: &str) -> Response {
    page(status, &format!("<h1>Tavio Generator</h1>\n<p>{}</p>", escape(words)), false)
}

/// `GET /invite/{token}` (no sign-in): "Hello <name>, you are invited to Tavio Generator.", a Download button and "Then
/// open Tavio Generator and paste this page's address." A link that does not work (unknown, used, run out, taken back)
/// gets one sentence and 404.
pub async fn invite(State(st): State<AppState>, Path(token): Path<String>) -> Response {
    let invite = match open_invite(&st.db, token_hash(&token)).await {
        Ok(Some(invite)) => invite,
        Ok(None) => return sentence(StatusCode::NOT_FOUND, INVITE_GONE),
        Err(_) => return sentence(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server. Try again in a minute."),
    };
    let hello = match invite.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => format!("Hello {}, you are invited to Tavio Generator.", escape(name)),
        None => "Hello, you are invited to Tavio Generator.".to_string(),
    };
    let download = escape(&format!("{}/download", public_url(&st)));
    let body = format!(
        "<h1>{hello}</h1>\n<a class=\"button\" href=\"{download}\">Download Tavio Generator</a>\n\
         <p>Then open Tavio Generator and paste this page's address.</p>\n\
         <button class=\"quiet\" id=\"copy\" type=\"button\">Copy this page's address</button>"
    );
    page(StatusCode::OK, &body, true)
}

/// `GET /reset/{token}` (no sign-in): what a person who opens their reset link in a browser reads. The password is set
/// in the app, so the page says where to paste the link and offers to copy it. Looking at the page uses nothing up. A
/// link that does not work (unknown, used, run out, taken back) gets one sentence and 404.
pub async fn reset(State(st): State<AppState>, Path(token): Path<String>) -> Response {
    let name = match open_reset(&st.db, token_hash(&token)).await {
        Ok(Some((_, name, _))) => name,
        Ok(None) => return sentence(StatusCode::NOT_FOUND, RESET_GONE),
        Err(_) => return sentence(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server. Try again in a minute."),
    };
    let body = format!(
        "<h1>Hello {}, set your new password in Tavio Generator.</h1>\n\
         <p>Open Tavio Generator. On the sign-in screen press &quot;I have a reset link&quot; and paste this page's address.</p>\n\
         <button class=\"quiet\" id=\"copy\" type=\"button\">Copy this page's address</button>\n\
         <p>The link works once, within {RESET_HOURS} hours.</p>",
        escape(name.trim())
    );
    page(StatusCode::OK, &body, true)
}

/// `GET /download` (no sign-in): the newest Windows installer the server offers (the one `latest.json` in
/// `TAKES_RELEASES_DIR` names, the same file `/v1/app/files/` serves), as a download under its own file name; the
/// browser is sent on when that installer is kept elsewhere. Nothing published: a small page that says so (404).
pub async fn download(State(st): State<AppState>) -> Response {
    let found = updates::newest_installer(st.cfg.releases_dir.as_deref(), &st.cfg.public_url).await;
    match found {
        Some(Installer::Here(name)) => match updates::file(State(st), Path(name)).await {
            Ok(r) => r,
            Err(_) => no_installer(),
        },
        Some(Installer::Elsewhere(url)) => {
            let sent = axum::http::Response::builder()
                .status(StatusCode::FOUND)
                .header(header::LOCATION, url.as_str())
                .header(header::CACHE_CONTROL, "no-store")
                .body(axum::body::Body::empty());
            sent.unwrap_or_else(|_| no_installer())
        }
        None => no_installer(),
    }
}

fn no_installer() -> Response {
    sentence(StatusCode::NOT_FOUND, "No installer has been published yet.")
}

/// `GET /` (no sign-in): what the app is, that it is for the team only, and the link to the privacy policy.
pub async fn home(State(st): State<AppState>) -> Response {
    let privacy = escape(&format!("{}/privacy", public_url(&st)));
    let body = format!(
        "<h1>Tavio Generator</h1>\n\
         <p>The video app of the Tavio team. Editors make videos with AI video services from one Windows app, and send \
         their finished videos to the team's one Google Drive.</p>\n\
         <p>It is for the team only: people join with an invite link from their manager.</p>\n\
         <p><a href=\"{privacy}\">Privacy policy</a></p>"
    );
    page(StatusCode::OK, &body, false)
}

/// `GET /privacy` (no sign-in): who uses the app, what it keeps (on the team's server: records and small pictures; the
/// full files are on the laptop that made them), where it goes, what its Google Drive access is for (one company
/// Google account that the owner connects; its sign-in kept sealed on the team's server; full files going from the
/// laptops straight into that Drive) and how to remove it, and whom to ask (`TAKES_CONTACT_EMAIL`, else the team's
/// administrator).
pub async fn privacy(State(st): State<AppState>) -> Response {
    let home = escape(&format!("{}/", public_url(&st)));
    let contact = match st.cfg.contact_email.as_deref() {
        Some(email) => {
            let email = escape(email);
            format!("Questions about this policy: <a href=\"mailto:{email}\">{email}</a>.")
        }
        None => "Questions about this policy: Ask the team's administrator.".to_string(),
    };
    let body = format!(
        "<h1>Privacy policy</h1>\n\
         <p>Tavio Generator is the video app of a team: editors make videos with AI video services from one Windows app, \
         and the team's managers look after its keys and spending. The team runs it on its own server; it is not a public \
         service. This page says what it keeps, where that goes and why. It was last changed on 24 November 2026.</p>\n\
         <h2>Who uses it</h2>\n\
         <p>Only people invited by the team's managers. There is no public sign-up.</p>\n\
         <h2>What it keeps</h2>\n\
         <ul>\n\
         <li>Each person's name and email, and their password in a scrambled form that cannot be turned back into the \
         password. A person who signs in with Google has Google's number for their Google account kept instead.</li>\n\
         <li>A record of the videos and pictures each person makes: the prompt, the settings, when it was made and \
         what each video cost.</li>\n\
         <li>A small picture of each of them, and of each reference picture and video.</li>\n\
         <li>Sign-in sessions, and a record of the changes managers make.</li>\n\
         </ul>\n\
         <p>The full pictures and videos are not kept on the team's server. Each one is on the laptop that made it, and \
         a reference file stays on the laptop it was added on.</p>\n\
         <p>Editors see their own videos, the projects a teammate shared with them and what the team saved to its \
         library. Managers and admins see the team's work and spending, to review it.</p>\n\
         <h2>Where it goes</h2>\n\
         <ul>\n\
         <li>The video services the team uses (Revana and Kie) receive each video's prompt and references, so that they \
         can make it.</li>\n\
         <li>When a person presses Send to Drive, the full pictures and videos they made in that project go from their \
         laptop straight into the team's Google Drive. They do not pass through the team's server, and nothing is sent \
         there by itself.</li>\n\
         </ul>\n\
         <p>This information is never sold, never shared with advertisers and never used for advertising. The app has no \
         analytics and no tracking.</p>\n\
         <h2>Signing in with Google</h2>\n\
         <p>A person can sign in with their Google account. Tavio Generator then asks Google only who they are: their \
         name and their email address. It keeps the email address, the name and Google's number for that account, to \
         know the person the next time. It never sees the Google password, and this sign-in gives it no access to mail, \
         files or anything else in the person's Google account.</p>\n\
         <h2>Google Drive</h2>\n\
         <p>The team uses one Google Drive: the Drive of one company Google account. The team's owner connects that \
         account once, in the app. Nobody else on the team signs in to Google for Drive, and nobody else is told which \
         account it is.</p>\n\
         <p>When the owner connects it, Tavio Generator asks Google for two things: the account's email address, to \
         show the owner which account is connected, and permission to see, edit and create the files it makes itself \
         (Google calls this permission drive.file). It can open only the files it creates in that Drive, never any \
         other file there. It uses this for one thing: when a person presses Send to Drive, the full pictures and \
         videos they made in a project are put into a folder named Tavio Generator in that Drive, in a folder of the \
         project. A manager can let anyone with the link view a project's folder, and can take that back. The app never \
         deletes anything in the Drive.</p>\n\
         <p>The sign-in of that Google account is kept on the team's server, locked with the server's own key, next to \
         the team's other keys. It is not kept on any laptop. For each file the server asks Google for a one-time \
         upload address, and the laptop sends the file to that address, straight to Google. The server keeps the links \
         of the files and folders that were sent, so that the app can say where a full file is.</p>\n\
         <p>Tavio Generator's use and transfer of information received from Google APIs adheres to the \
         <a href=\"https://developers.google.com/terms/api-services-user-data-policy\">Google API Services User Data \
         Policy</a>, including the Limited Use requirements.</p>\n\
         <h2>Removing access</h2>\n\
         <ul>\n\
         <li>The owner can disconnect the Google Drive in the app's Settings at any time. The server then forgets the \
         sign-in and tells Google to end it. The files stay in the Drive and belong to the company.</li>\n\
         <li>Whoever holds the Google account can also remove the app's access at \
         <a href=\"https://myaccount.google.com/connections\">myaccount.google.com/connections</a>.</li>\n\
         <li>A person who leaves the team is switched off by a manager and can no longer sign in. The records and small \
         pictures of their work stay in the team's history, which belongs to the team. Their full files stay on their \
         laptop, and what they sent stays in the team's Drive.</li>\n\
         </ul>\n\
         <h2>Contact</h2>\n\
         <p>{contact}</p>\n\
         <p><a href=\"{home}\">Tavio Generator</a></p>"
    );
    page_in(StatusCode::OK, true, &body, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_special_character_is_escaped() {
        assert_eq!(escape(r#"<b>"Sara" & 'Co'</b>"#), "&lt;b&gt;&quot;Sara&quot; &amp; &#39;Co&#39;&lt;/b&gt;");
        assert_eq!(escape("Sara Khan"), "Sara Khan");
        assert_eq!(escape("Zoë"), "Zoë");
    }
}
