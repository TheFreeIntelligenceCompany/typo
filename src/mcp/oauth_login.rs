//! Browser authorization code flow for the MCP shell command.
use super::{http, oauth_discovery, oauth_refresh, oauth_store::Store};
use crate::{Error, provider::config_value};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, BufReader, IsTerminal, Write},
    net::TcpListener,
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Debug)]
pub(super) struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sign-in cancelled")
    }
}
impl std::error::Error for Cancelled {}

/// Nobody finished in the browser in time. Kept apart from a sign-in the user left.
#[derive(Debug)]
pub(super) struct TimedOut(String);
impl std::fmt::Display for TimedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::oauth_http::timed_out(&self.0, "/mcp"))
    }
}
impl std::error::Error for TimedOut {}

fn secure(value: &str) -> Result<Url, Error> {
    let url = http::server_url(value)?;
    if !http::secure_endpoint(&url) || !url.username().is_empty() || url.password().is_some() {
        return Err("Invalid OAuth endpoint".into());
    }
    Ok(url)
}

fn nonce() -> Result<[u8; 32], Error> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn callback(settings: &Value, previous: &Value) -> Result<(TcpListener, Url), Error> {
    let mut url = Url::parse(
        settings["callbackUrl"]
            .as_str()
            .unwrap_or("http://127.0.0.1/callback"),
    )?;
    let host = match url.host_str() {
        Some("localhost" | "127.0.0.1") => "127.0.0.1",
        Some("[::1]") => "::1",
        _ => return Err("Callback must use a loopback address".into()),
    };
    let fixed = url.port().or_else(|| settings["callbackPort"].as_u16());
    let previous_port = previous["clientInformation"]["redirect_uris"][0]
        .as_str()
        .and_then(|v| Url::parse(v).ok())
        .and_then(|u| u.port());
    let listener =
        TcpListener::bind((host, fixed.or(previous_port).unwrap_or(0))).or_else(|err| {
            if fixed.is_none() && previous_port.is_some() {
                TcpListener::bind((host, 0))
            } else {
                Err(err)
            }
        })?;
    url.set_port(Some(listener.local_addr()?.port()))
        .map_err(|_| "Invalid callback port")?;
    listener.set_nonblocking(true)?;
    Ok((listener, url))
}

fn field(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
fn unique_field(url: &Url, key: &str) -> Result<Option<String>, Error> {
    let mut values = url
        .query_pairs()
        .filter(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned());
    let first = values.next();
    if values.next().is_some() {
        return Err("The redirect URL contains duplicate OAuth fields".into());
    }
    Ok(first)
}
fn callback_fields_unique(url: &Url) -> bool {
    ["state", "code", "error", "error_description", "iss"]
        .iter()
        .all(|key| unique_field(url, key).is_ok())
}
fn authorization_response(url: &Url, state: &str) -> Result<(String, Option<String>), Error> {
    if unique_field(url, "state")?.as_deref() != Some(state) {
        return Err("The redirect URL belongs to a different sign-in".into());
    }
    if let Some(error) = unique_field(url, "error")? {
        return Err(unique_field(url, "error_description")?.unwrap_or(error).into());
    }
    let code = unique_field(url, "code")?
        .filter(|s| !s.is_empty())
        .ok_or("The redirect URL does not contain an authorization code")?;
    Ok((code, unique_field(url, "iss")?))
}

pub(crate) fn browser_request(
    stream: &mut (impl io::Read + Write),
    redirect: &Url,
    state: &str,
) -> Result<Option<Url>, Error> {
    browser_request_validated(stream, redirect, state, |_| true)
}

pub(crate) fn browser_request_validated(
    stream: &mut (impl io::Read + Write),
    redirect: &Url,
    state: &str,
    validate: impl FnOnce(&Url) -> bool,
) -> Result<Option<Url>, Error> {
    use std::io::Read;
    let mut request = String::new();
    BufReader::new(&mut *stream)
        .take(8192)
        .read_line(&mut request)?;
    let mut words = request.split_whitespace();
    let url = words
        .next()
        .filter(|&method| method == "GET")
        .and_then(|_| words.next())
        .and_then(|target| redirect.join(target).ok());
    let valid = url.as_ref().is_some_and(|u| {
        u.origin() == redirect.origin()
            && u.path() == redirect.path()
            && field(u, "state").as_deref() == Some(state)
    });
    let accepted = valid && url.as_ref().is_some_and(callback_fields_unique);
    let success = accepted
        && url
            .as_ref()
            .is_some_and(|u| authorization_response(u, state).is_ok() && validate(u));
    let (status, text) = if success {
        ("200 OK", "Browser step complete. Return to Typo to check sign-in.")
    } else if accepted {
        (
            "400 Bad Request",
            "Sign-in did not finish. Return to Typo and try again.",
        )
    } else {
        (
            "400 Bad Request",
            "This link did not complete sign-in. Typo is still waiting. Return to Typo and open the latest sign-in link.",
        )
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    Ok(url.filter(|_| accepted))
}

#[cfg(any(unix, windows))]
fn draw_sign_in(
    term: &mut crate::terminal::Terminal,
    name: &str,
    url: &Url,
    input: &str,
    status: &str,
) -> Result<(), Error> {
    use crate::modal::{self, Layout, Modal};
    let layout = Layout::of(term);
    let w = layout.width;
    let guidance = modal::text(
        "Sign in in your browser. If it cannot reach this machine, paste the URL it was redirected to.",
        w,
        crate::canvas::muted,
    );
    let room = w.saturating_sub(8).max(1);
    let shown = crate::session_picker::tail_ellipsis(&crate::session_list::clean(input), room);
    let field = format!("{}{shown}\x1b[7m \x1b[27m", crate::canvas::accent("URL: "));
    let mut link = modal::text(url.as_str(), w, crate::canvas::accent);
    let status = modal::text(status, w, crate::canvas::muted);
    // The field stays on screen: the link is cut first, and Tab still copies all of it.
    let spare = layout.rows.saturating_sub(2 + status.len().max(1));
    let explain = spare > guidance.len();
    let spare = spare - if explain { guidance.len() } else { 0 };
    if link.len() > spare {
        link.truncate(spare.saturating_sub(1));
        link.push(crate::canvas::muted("… Tab copies the whole link"));
    }
    let mut rows = if explain { guidance } else { Vec::new() };
    rows.extend(link);
    rows.push(String::new());
    rows.push(field);
    rows.extend(status);
    let cancel = term.key_label(crate::terminal::Key::Cancel, "Esc").to_owned();
    let hint = [
        format!("Enter save   Tab copy link   {cancel} cancel"),
        format!("Tab copy   {cancel} cancel"),
    ]
    .into_iter()
    .find(|hint| crate::width::visible_width(hint) <= w)
    .unwrap_or_else(|| format!("{cancel} cancel"));
    Modal { rows, hint, ..Modal::new(format!("Sign in to MCP server {name}")) }.draw(term)?;
    Ok(())
}

fn wait(
    listener: TcpListener,
    redirect: &Url,
    state: &str,
    timeout: Duration,
    cancel: Option<&crate::provider::Cancellation>,
    // The server and its sign-in page, shown in the box when the terminal is ours.
    (name, sign_in_url): (&str, &Url),
    announce: impl FnOnce(bool) -> Result<(), Error>,
) -> Result<(String, Option<String>), Error> {
    let (tx, rx) = mpsc::channel();
    if cancel.is_none() && io::stdin().is_terminal() {
        eprintln!("If the browser cannot reach this machine, paste the URL it was redirected to:");
        thread::spawn(move || {
            let mut line = String::new();
            let _ = io::stdin().read_line(&mut line);
            let _ = tx.send(line);
        });
    }
    #[cfg(any(unix, windows))]
    let mut terminal = if cancel.is_some() && io::stdin().is_terminal() {
        Some(crate::terminal::Terminal::open(
            crate::terminal::Mode::DialogInput,
        )?)
    } else {
        None
    };
    #[cfg(any(unix, windows))]
    let boxed = terminal.is_some();
    #[cfg(not(any(unix, windows)))]
    let boxed = false;
    announce(boxed)?;
    #[cfg(any(unix, windows))]
    let mut input = String::new();
    #[cfg(any(unix, windows))]
    let mut status = String::new();
    #[cfg(any(unix, windows))]
    if let Some(term) = &mut terminal {
        draw_sign_in(term, name, sign_in_url, &input, &status)?;
    }
    let start = Instant::now();
    while start.elapsed() < timeout && !cancel.is_some_and(crate::provider::Cancellation::aborted) {
        #[cfg(any(unix, windows))]
        let received_key = if let Some(term) = &mut terminal {
            use crate::terminal::Key;
            let key = term.poll_key()?;
            let received = key.is_some();
            match key {
                Some(Key::Cancel | Key::Interrupt | Key::Eof) => return Err(Cancelled.into()),
                Some(Key::Enter) if !input.trim().is_empty() => match pasted(input.trim(), state) {
                    Pasted::Done(result) => return result,
                    // The box and the text stay, to be corrected; the time keeps running.
                    Pasted::Again(why) => status = why,
                },
                Some(Key::Text(c)) if !c.is_control() => input.push(c),
                Some(Key::Erase) => {
                    input.pop();
                }
                Some(Key::Clear) => input.clear(),
                Some(Key::Paste) => input.push_str(term.paste()?.trim()),
                // The link wraps inside the box, so it cannot be selected cleanly.
                Some(Key::Scope) => {
                    status = if crate::clipboard::copy(sign_in_url.as_str()).is_ok() {
                        "Copy requested. Paste in your browser."
                    } else {
                        "Could not copy. Select the link above."
                    }
                    .into()
                }
                _ => {}
            }
            if received {
                draw_sign_in(term, name, sign_in_url, &input, &status)?;
            }
            received
        } else {
            false
        };
        #[cfg(not(any(unix, windows)))]
        let received_key = false;
        if let Ok(line) = rx.try_recv() {
            if line.trim().is_empty() {
                return Err(Cancelled.into());
            }
            return authorization_response(
                &Url::parse(line.trim())
                    .map_err(|_| "Expected the full redirect URL from the browser address bar")?,
                state,
            );
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                // macOS and BSD hand down the listener's nonblocking flag, which
                // would make the read fail before the request arrives.
                stream.set_nonblocking(false)?;
                stream.set_read_timeout(Some(Duration::from_millis(500)))?;
                if let Ok(Some(url)) = browser_request(&mut stream, redirect, state) {
                    return authorization_response(&url, state);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if !received_key {
                    thread::sleep(Duration::from_millis(25));
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    if cancel.is_some_and(crate::provider::Cancellation::aborted) {
        return Err(Cancelled.into());
    }
    Err(TimedOut(name.to_owned()).into())
}

/// What Enter does with a pasted address.
#[cfg(any(unix, windows))]
enum Pasted {
    /// This sign-in's answer, or the server's refusal of it.
    Done(Result<(String, Option<String>), Error>),
    /// Not an answer to this sign-in: say why and wait for another.
    Again(String),
}

#[cfg(any(unix, windows))]
fn pasted(input: &str, state: &str) -> Pasted {
    let Ok(url) = Url::parse(input) else {
        return Pasted::Again("Paste the full address from the browser's address bar.".into());
    };
    let refused = unique_field(&url, "state").ok().flatten().as_deref() == Some(state)
        && unique_field(&url, "error").is_ok_and(|error| error.is_some());
    match authorization_response(&url, state) {
        Err(error) if !refused => Pasted::Again(format!("{error}.")),
        result => Pasted::Done(result),
    }
}

pub(crate) fn open_browser(url: &Url) {
    if crate::freepi::auth::headless() {
        return;
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "rundll32"
    } else {
        "xdg-open"
    };
    let mut cmd = crate::process_env::command(opener);
    if cfg!(windows) {
        cmd.arg("url.dll,FileProtocolHandler");
    }
    if let Ok(mut browser) = cmd
        .arg(url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        thread::spawn(move || {
            let _ = browser.wait();
        });
    }
}

pub(super) fn sign_in(
    name: &str,
    server: &Url,
    settings: &Value,
    challenge: &http::AuthRequired,
    timeout: Duration,
) -> Result<(), Error> {
    sign_in_with_cancel(name, server, settings, challenge, timeout, None)
}

pub(super) fn sign_in_with_cancel(
    name: &str,
    server: &Url,
    settings: &Value,
    challenge: &http::AuthRequired,
    timeout: Duration,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<(), Error> {
    let store = Store::new(name, server)?;
    let settings = store.resolve_settings(settings)?;
    let previous = store.load()?;
    let (listener, redirect) = callback(&settings, &previous)?;
    let next = authorize(
        server,
        &settings,
        challenge,
        &previous,
        &redirect,
        oauth_refresh::post,
        |url, state| {
            wait(listener, &redirect, state, timeout, cancel, (name, url), |boxed| {
                if !boxed {
                    println!("Sign in to MCP server \"{name}\" in your browser:\n{url}");
                    io::stdout().flush()?;
                }
                open_browser(url);
                Ok(())
            })
        },
    )?;
    store.save_login(&previous, next)
}

fn authorize(
    server: &Url,
    settings: &Value,
    challenge: &http::AuthRequired,
    previous: &Value,
    redirect: &Url,
    post: impl Fn(&str) -> Result<(u16, String), Error>,
    browser: impl FnOnce(&Url, &str) -> Result<(String, Option<String>), Error>,
) -> Result<Value, Error> {
    let discovery = oauth_discovery::discover(
        server.as_str(),
        &previous["discovery"],
        settings["authServerMetadataUrl"].as_str(),
        challenge.resource.as_ref(),
    )?;
    let resource = oauth_refresh::resource(server.as_str(), &discovery)?;
    let metadata = &discovery["authorizationServerMetadata"];
    let issuer = secure(
        discovery["authorizationServerUrl"]
            .as_str()
            .ok_or("Missing issuer")?,
    )?;
    let default = issuer.join("/authorize")?;
    let mut url = secure(
        metadata["authorization_endpoint"]
            .as_str()
            .unwrap_or(default.as_str()),
    )?;
    if !metadata.is_null()
        && !metadata["response_types_supported"]
            .members()
            .any(|v| v == "code")
    {
        return Err("Authorization server does not support authorization codes".into());
    }
    if metadata["code_challenge_methods_supported"].is_array()
        && !metadata["code_challenge_methods_supported"]
            .members()
            .any(|v| v == "S256")
    {
        return Err("Authorization server does not support PKCE S256".into());
    }
    let mut scopes = Vec::new();
    for s in [
        settings["scope"].as_str(),
        previous["tokens"]["scope"]
            .as_str()
            .filter(|_| challenge.step_up && challenge.scope.is_some()),
        challenge.scope.as_deref(),
    ]
    .into_iter()
    .flatten()
    .flat_map(str::split_whitespace)
    {
        if !scopes.contains(&s) {
            scopes.push(s);
        }
    }
    if scopes.is_empty() {
        scopes.extend(
            discovery["resourceMetadata"]["scopes_supported"]
                .members()
                .filter_map(Value::as_str),
        );
    }
    let scope = scopes.join(" ");
    let mut next = object! {serverUrl:server.as_str()};
    let client = if let Some(id) = settings["clientId"].as_str().filter(|s| !s.is_empty()) {
        id.to_owned()
    } else {
        let stored = &previous["clientInformation"];
        let client = if stored["redirect_uris"]
            .members()
            .any(|v| v.as_str() == Some(redirect.as_str()))
            && stored["client_id"].is_string()
        {
            stored.clone()
        } else {
            if !metadata.is_null() && !metadata["registration_endpoint"].is_string() {
                return Err(
                    "Authorization server does not support dynamic client registration".into(),
                );
            }
            let fallback = issuer.join("/register")?;
            let endpoint = secure(
                metadata["registration_endpoint"]
                    .as_str()
                    .unwrap_or(fallback.as_str()),
            )?;
            let mut registration = object! {client_name:settings["clientName"].as_str().unwrap_or("typo"),redirect_uris:[redirect.as_str()],grant_types:["authorization_code","refresh_token"],response_types:["code"],token_endpoint_auth_method:"none"};
            if !scope.is_empty() {
                registration["scope"] = scope.as_str().into();
            }
            let config = format!(
                "url = {}\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
                config_value(endpoint.as_str()),
                config_value(&registration.dump())
            );
            let (status, body) = post(&config)?;
            if !(200..300).contains(&status) {
                return Err(format!("HTTP {status} registering OAuth client").into());
            }
            json::parse(&body)?
        };
        let id = client["client_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing registered client ID")?
            .to_owned();
        next["clientInformation"] = client;
        id
    };
    let verifier = URL_SAFE_NO_PAD.encode(nonce()?);
    let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = nonce()?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    {
        let replaced = [
            "response_type",
            "client_id",
            "code_challenge",
            "code_challenge_method",
            "redirect_uri",
            "state",
        ];
        let keep = url
            .query_pairs()
            .filter(|(k, _)| {
                !(replaced.contains(&k.as_ref())
                    || k == "scope" && !scope.is_empty()
                    || k == "prompt" && scopes.contains(&"offline_access")
                    || k == "resource" && resource.is_some())
            })
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>();
        let mut query = url.query_pairs_mut();
        query.clear().extend_pairs(&keep);
        for (key, value) in [
            ("response_type", "code"),
            ("client_id", &client),
            ("code_challenge", &digest),
            ("code_challenge_method", "S256"),
            ("redirect_uri", redirect.as_str()),
            ("state", &state),
        ] {
            query.append_pair(key, value);
        }
        if !scope.is_empty() {
            query.append_pair("scope", &scope);
        }
        if scopes.contains(&"offline_access") {
            query.append_pair("prompt", "consent");
        }
        if let Some(resource) = resource {
            query.append_pair("resource", resource);
        }
    }
    let (code, iss) = browser(&url, &state)?;
    if !metadata.is_null()
        && (iss.is_some() || metadata["authorization_response_iss_parameter_supported"] == true)
        && iss.as_deref() != metadata["issuer"].as_str()
    {
        return Err("OAuth authorization response issuer mismatch".into());
    }
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("grant_type", "authorization_code")
        .append_pair("code", &code)
        .append_pair("code_verifier", &verifier)
        .append_pair("redirect_uri", redirect.as_str());
    let Some(oauth_refresh::Exchange::Renewed {
        mut tokens,
        discovery,
    }) = oauth_refresh::token_request(server.as_str(), &next, settings, discovery, form, post)?
    else {
        return Err("OAuth authorization code exchange failed".into());
    };
    if !scope.is_empty() && !tokens.has_key("scope") {
        tokens["scope"] = scope.into();
    }
    next["tokens"] = tokens;
    if let Some(discovery) = discovery {
        next["discovery"] = discovery;
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn previous() -> Value {
        object! {
            serverUrl:"https://docs.example/mcp",
            discovery:{
                authorizationServerUrl:"https://issuer.example/",
                authorizationServerMetadata:{
                    issuer:"https://issuer.example/",authorization_endpoint:"https://issuer.example/authorize?existing=keep&state=stale",
                    registration_endpoint:"https://issuer.example/register",token_endpoint:"https://issuer.example/token",
                    response_types_supported:["code"],code_challenge_methods_supported:["S256"],authorization_response_iss_parameter_supported:true
                },
                resourceMetadata:{resource:"https://docs.example/mcp"}
            },
            tokens:{scope:"read"}
        }
    }

    #[test]
    fn dynamic_registration_and_code_exchange_bind_to_the_same_verifier_and_redirect() {
        let server = Url::parse("https://docs.example/mcp").unwrap();
        let redirect = Url::parse("http://127.0.0.1:8000/finish").unwrap();
        let prior = previous();
        let challenge = http::AuthRequired {
            resource: None,
            scope: Some("read write".into()),
            step_up: true,
        };
        let pkce = RefCell::new(None);
        let next = authorize(&server, &object!{scope:"offline_access",clientName:"fixture"}, &challenge, &prior, &redirect,
            |config| {
                let field = |name:&str| -> String {
                    let line = config.lines().find_map(|l|l.strip_prefix(&format!("{name} = "))).unwrap();
                    json::parse(line).unwrap().as_str().unwrap().to_owned()
                };
                let body = field("data-binary");
                match field("url").as_str() {
                    "https://issuer.example/register" => {
                        let mut registration = json::parse(&body).unwrap();
                        assert_eq!(registration["redirect_uris"][0],redirect.as_str());
                        assert_eq!(registration["scope"],"offline_access read write");
                        assert_eq!(registration["client_name"],"fixture");
                        registration["client_id"]="registered".into();
                        Ok((201,registration.dump()))
                    }
                    "https://issuer.example/token" => {
                        let params = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect::<std::collections::BTreeMap<_,_>>();
                        assert_eq!(params["grant_type"], "authorization_code");
                        assert_eq!(params["redirect_uri"], redirect.as_str());
                        assert_eq!(params["client_id"], "registered");
                        assert_eq!(params["code"],"test auth code");
                        assert_eq!(params["resource"],server.as_str());
                        let digest=URL_SAFE_NO_PAD.encode(Sha256::digest(params["code_verifier"].as_bytes()));
                        assert_eq!(Some(digest),*pkce.borrow());
                        Ok((200,object!{access_token:"token",token_type:"Bearer",refresh_token:"fresh"}.dump()))
                    }
                    _ => panic!("unexpected issuer request")
                }
            },
            |url,state| {
                assert_eq!(field(url,"scope").as_deref(),Some("offline_access read write"));
                assert_eq!(field(url,"prompt").as_deref(),Some("consent"));
                assert_eq!(field(url,"existing").as_deref(),Some("keep"));
                assert_eq!(field(url,"state").as_deref(),Some(state));
                assert_eq!(url.query_pairs().filter(|(k,_)|k=="state").count(),1);
                assert_eq!(field(url,"code_challenge_method").as_deref(),Some("S256"));
                *pkce.borrow_mut()=field(url,"code_challenge");
                let mut callback=redirect.clone();
                callback.query_pairs_mut().append_pair("code","test auth code").append_pair("state",state).append_pair("iss","https://issuer.example/");
                authorization_response(&callback,state)
            }
        ).unwrap();
        assert_eq!(next["tokens"]["access_token"], "token");
        assert_eq!(next["tokens"]["scope"], "offline_access read write");
        assert_eq!(next["clientInformation"]["client_id"], "registered");
        assert_eq!(next["discovery"], prior["discovery"]);
    }

    #[test]
    fn a_wrong_paste_is_asked_again_and_a_refusal_ends_the_sign_in() {
        for wrong in ["code=abc", "http://127.0.0.1/callback?state=other&code=abc", "http://127.0.0.1/callback?state=right"] {
            let Pasted::Again(why) = pasted(wrong, "right") else { panic!("{wrong} ended the sign-in") };
            assert!(!why.contains("abc"), "{why}");
        }
        assert!(matches!(pasted("http://127.0.0.1/callback?state=right&code=abc", "right"), Pasted::Done(Ok(_))));
        assert!(matches!(pasted("http://127.0.0.1/callback?state=right&error=access_denied", "right"), Pasted::Done(Err(_))));
    }

    #[test]
    fn a_sign_in_that_runs_out_of_time_is_not_reported_as_cancelled() {
        let (listener, redirect) = callback(&object! {}, &Value::Null).unwrap();
        let url = Url::parse("https://issuer.example/authorize").unwrap();
        // Given a cancellation, so standard input is not read for a pasted address.
        let cancel = crate::provider::Cancellation::default();
        let error = wait(listener, &redirect, "right", Duration::from_millis(1), Some(&cancel), ("docs", &url), |_| Ok(())).unwrap_err();
        assert!(error.is::<TimedOut>(), "{error}");
        assert_eq!(error.to_string(), "docs sign-in timed out. Run /mcp to try again.");
    }

    #[test]
    fn callback_waits_for_a_request_that_arrives_after_the_connection() {
        let (listener, redirect) = callback(&object! {}, &Value::Null).unwrap();
        let port = redirect.port().unwrap();
        let (tx, rx) = mpsc::channel();
        let url = Url::parse("https://issuer.example/authorize").unwrap();
        let (code, _) = wait(
            listener,
            &redirect,
            "right",
            Duration::from_secs(5),
            None,
            ("docs", &url),
            |_| {
                thread::spawn(move || {
                    use std::io::Read;
                    // A browser preconnect: the request follows later.
                    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                    thread::sleep(Duration::from_millis(200));
                    let mut response = String::new();
                    let _ = stream.write_all(b"GET /callback?state=right&code=ok HTTP/1.1\r\n\r\n");
                    let _ = stream.read_to_string(&mut response);
                    let _ = tx.send(response);
                });
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(code, "ok");
        assert!(rx.recv().unwrap().starts_with("HTTP/1.1 200 OK"));
    }

    #[test]
    fn browser_callback_accepts_only_the_registered_path_and_state() {
        // A single duplex stream contains the HTTP request, then the response.
        let redirect = Url::parse("http://127.0.0.1:8000/finish").unwrap();
        for (path, matched, status) in [
            ("/finish?state=right&code=ok", true, "200 OK"),
            (
                "/finish?state=right&error=access_denied",
                true,
                "400 Bad Request",
            ),
            ("/finish?state=wrong&code=ok", false, "400 Bad Request"),
            (
                "/finish?state=right&code=first&code=second",
                false,
                "400 Bad Request",
            ),
            (
                "/finish?state=right&state=other&code=ok",
                false,
                "400 Bad Request",
            ),
            ("/other?state=right&code=ok", false, "400 Bad Request"),
        ] {
            let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:8000\r\n\r\n");
            let mut stream = io::Cursor::new(request.into_bytes());
            let result = browser_request(&mut stream, &redirect, "right").unwrap();
            assert_eq!(result.is_some(), matched);
            let wire = String::from_utf8(stream.into_inner()).unwrap();
            let response = wire
                .split_once("\r\n\r\n")
                .expect("request headers are serialized")
                .1;
            let (response_headers, body) = response
                .split_once("\r\n\r\n")
                .expect("response headers and body are serialized");
            assert!(response_headers.starts_with(&format!("HTTP/1.1 {status}")));
            if status == "200 OK" {
                assert!(body.contains("Browser step complete"));
                assert!(body.contains("Return to Typo to check sign-in"));
                assert!(!body.contains("Signed in"));
            } else {
                assert!(body.contains("Return to Typo"));
                if matched {
                    assert!(body.contains("try again"));
                } else {
                    assert!(body.contains("Typo is still waiting"));
                    assert!(body.contains("latest sign-in link"));
                }
            }
            for private_value in [
                "right",
                "wrong",
                "other",
                "ok",
                "first",
                "second",
                "access_denied",
            ] {
                assert!(!body.contains(private_value));
            }
        }
    }

    #[test]
    fn rejects_a_callback_from_another_login_or_issuer_before_code_exchange() {
        let redirect = Url::parse("http://127.0.0.1:8000/callback?state=wrong&code=test").unwrap();
        assert!(authorization_response(&redirect, "expected").is_err());
        let server = Url::parse("https://docs.example/mcp").unwrap();
        let settings = object! {clientId:"configured"};
        let challenge = http::AuthRequired {
            resource: None,
            scope: None,
            step_up: false,
        };
        for issuer in [None, Some("https://other.example".to_owned())] {
            let err = authorize(
                &server,
                &settings,
                &challenge,
                &previous(),
                &redirect,
                |_| panic!("unexpected token exchange"),
                |_, _| Ok(("code".into(), issuer)),
            )
            .unwrap_err();
            assert!(err.to_string().contains("issuer mismatch"));
        }
    }
}
