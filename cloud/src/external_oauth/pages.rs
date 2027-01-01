//! The few pages of the authorization server: no scripts, no external files,
//! never framed, and everything shown is escaped.
use super::{
    store::{ClientRow, DeviceChoice, GrantRow},
    ExternalSettings,
};
use axum::{
    http::{header, HeaderName, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Response},
};
use url::Url;

const STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;background:#111318;color:#e8e8ec;margin:0;padding:24px}main{max-width:440px;margin:auto}label{display:block;margin:12px 0}input[type=email],input[type=password],select{display:block;width:100%;box-sizing:border-box;padding:10px;font:inherit}button{font:inherit;padding:10px 16px;margin:8px 8px 0 0;min-height:44px}.note{color:#a9adb8}.error{color:#ff9b9b}section{border-top:1px solid #333844;margin-top:24px;padding-top:8px}";

pub(super) fn escape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&#39;"),
            c => result.push(c),
        }
    }
    result
}

/// `form_target` is where a form of this page may end up after redirects.
fn page(status: StatusCode, head: &str, body: &str, form_target: Option<&str>) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">{head}<title>Alera</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>"
    );
    let mut response = (status, Html(html)).into_response();
    let extra = form_target
        .and_then(|uri| Url::parse(uri).ok())
        .map(|url| format!(" {}", url.origin().ascii_serialization()))
        .unwrap_or_default();
    let csp = format!(
        "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'{extra}"
    );
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    for (name, value) in [
        (header::X_FRAME_OPTIONS, "DENY"),
        // "no-referrer" would also make the browser send "Origin: null".
        (header::REFERRER_POLICY, "same-origin"),
        (HeaderName::from_static("x-content-type-options"), "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

pub(super) fn error(status: StatusCode, message: &str) -> Response {
    page(
        status,
        "",
        &format!(
            "<h1>Cannot Continue</h1><p class=\"error\">{}</p>",
            escape(message)
        ),
        None,
    )
}

/// A page instead of a redirect, because the policy of forms would also apply
/// to every redirect of the identity provider.
pub(super) fn continue_to(url: &str) -> Response {
    let url = escape(url);
    page(
        StatusCode::OK,
        &format!("<meta http-equiv=\"refresh\" content=\"0;url={url}\">"),
        &format!("<p><a href=\"{url}\">Continue to sign in</a></p>"),
        None,
    )
}

fn application(client: &ClientRow, redirect_uri: &str) -> String {
    let host = Url::parse(redirect_uri)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    format!(
        "<p><strong>{}</strong> wants to connect to Alera. You will return to <strong>{}</strong>.</p>",
        escape(&client.name),
        escape(&host)
    )
}

fn hidden(ticket: &str, csrf: &str) -> String {
    format!(
        "<input type=\"hidden\" name=\"request\" value=\"{}\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">",
        escape(ticket),
        escape(csrf)
    )
}

pub(super) fn sign_in(
    settings: &ExternalSettings,
    client: &ClientRow,
    redirect_uri: &str,
    ticket: &str,
    csrf: &str,
    problem: Option<&str>,
    status: StatusCode,
) -> Response {
    let fields = hidden(ticket, csrf);
    let mut body = format!("<h1>Sign In</h1>{}", application(client, redirect_uri));
    if let Some(problem) = problem {
        body.push_str(&format!(
            "<p class=\"error\" role=\"alert\">{}</p>",
            escape(problem)
        ));
    }
    body.push_str(&format!(
        "<form method=\"post\" action=\"/oauth/consent\">{fields}<label>Email<input type=\"email\" name=\"login\" autocomplete=\"username\" required maxlength=\"320\"></label><label>Password<input type=\"password\" name=\"password\" autocomplete=\"current-password\" required maxlength=\"1024\"></label><button name=\"action\" value=\"login\">Sign In</button></form>"
    ));
    for (offered, action, label) in [
        (settings.google, "google", "Continue with Google"),
        (settings.github, "github", "Continue with GitHub"),
    ] {
        if offered {
            body.push_str(&format!(
                "<form method=\"post\" action=\"/oauth/consent\">{fields}<button name=\"action\" value=\"{action}\">{label}</button></form>"
            ));
        }
    }
    page(status, "", &body, None)
}

pub(super) struct Consent<'a> {
    pub(super) client: &'a ClientRow,
    pub(super) redirect_uri: &'a str,
    pub(super) ticket: &'a str,
    pub(super) csrf: &'a str,
    pub(super) email: &'a str,
    pub(super) write_requested: bool,
    pub(super) computers: &'a [DeviceChoice],
    pub(super) grants: &'a [GrantRow],
}

pub(super) fn consent(view: Consent<'_>) -> Response {
    let fields = hidden(view.ticket, view.csrf);
    let mut body = format!(
        "<h1>Allow Access</h1>{}<p class=\"note\">Signed in as {}.</p>",
        application(view.client, view.redirect_uri),
        escape(view.email)
    );
    body.push_str(&format!(
        "<form method=\"post\" action=\"/oauth/consent\">{fields}"
    ));
    if view.computers.is_empty() {
        body.push_str("<p class=\"error\">No computer allows external access yet. The administrator has to set its access to read or full first.</p>");
    } else {
        body.push_str("<label>Computer<select name=\"runtime\" required>");
        for computer in view.computers {
            let limit = if computer.mcp_access == "read" {
                " (read only)"
            } else {
                ""
            };
            body.push_str(&format!(
                "<option value=\"{}\">{}{limit}</option>",
                escape(&computer.id),
                escape(&computer.name)
            ));
        }
        // Only what was asked for can be given.
        let choices = if view.write_requested {
            "<label><input type=\"radio\" name=\"access\" value=\"read\" checked> Read only: no file changes</label><label><input type=\"radio\" name=\"access\" value=\"write\"> Read and write: also change and commit files. If commands are also turned on in Alera on that computer, it can run programs there</label>"
        } else {
            "<label><input type=\"radio\" name=\"access\" value=\"read\" checked> Read only: no file changes</label>"
        };
        body.push_str("</select></label>");
        body.push_str(choices);
        body.push_str("<p class=\"note\">Also with read only, the application sees the whole task and the files of the shared projects, can take the work and can report back to the lead. It cannot change files.</p><p class=\"note\">Commands need read and write and a separate switch in Alera, off by default. A command runs as you on that computer: it can read and change anything you can, not only the shared project.</p><p class=\"note\">Alera on that computer still decides which projects it may touch.</p><button name=\"action\" value=\"approve\">Allow</button>");
    }
    body.push_str("<button name=\"action\" value=\"deny\" formnovalidate>Deny</button></form>");
    if !view.grants.is_empty() {
        body.push_str("<section><h2>Connected Applications</h2>");
        for grant in view.grants {
            let computer = view
                .computers
                .iter()
                .find(|computer| computer.id == grant.runtime_id)
                .map_or(grant.runtime_id.as_str(), |computer| computer.name.as_str());
            let access = if grant.can_write != 0 {
                "read and write (and commands, where that computer allows them)"
            } else {
                "read only (sees tasks and project files and reports to the lead, no file changes)"
            };
            let date = |at: i64| {
                chrono::DateTime::from_timestamp(at, 0)
                    .map(|time| time.format("%Y-%m-%d").to_string())
                    .unwrap_or_default()
            };
            body.push_str(&format!(
                "<form method=\"post\" action=\"/oauth/consent\">{fields}<input type=\"hidden\" name=\"grant\" value=\"{}\"><p>{} on {}, {access}. Connected {}, last renewed {}.</p><button name=\"action\" value=\"revoke\">Revoke Access</button></form>",
                escape(&grant.id),
                escape(&grant.client_name),
                escape(computer),
                date(grant.created_at),
                date(grant.last_used_at)
            ));
        }
        body.push_str("</section>");
    }
    page(StatusCode::OK, "", &body, Some(view.redirect_uri))
}
