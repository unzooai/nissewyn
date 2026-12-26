use super::super::{api_disconnect, api_sign_in, api_sign_in_status, credential, kept, load, Via};
use super::*;
use std::sync::Arc;

#[derive(Default)]
struct Seen {
    challenge: String,
    back: String,
    scope: String,
    access: String,
    refresh: String,
    renewals: usize,
    revoked: bool,
    /// The sign-in service claims to be another.
    lies: bool,
}

/// A service that signs people in: its MCP server and its sign-in in one.
fn service() -> (String, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (base, state) = (at.clone(), seen.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let (base, state) = (base.clone(), state.clone());
            std::thread::spawn(move || one(stream, &base, &state));
        }
    });
    (at, seen)
}

fn one(mut stream: TcpStream, base: &str, state: &Mutex<Seen>) {
    let (mut got, mut chunk) = (Vec::new(), [0u8; 4096]);
    let (head, body) = loop {
        let n = stream.read(&mut chunk).unwrap_or(0);
        got.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&got).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
            if body.len() >= length {
                break (head.to_string(), body.to_string());
            }
        }
        if n == 0 {
            return;
        }
    };
    let path = head.split(' ').nth(1).unwrap_or("").to_string();
    let form: HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
    let field = |k: &str| form.get(k).cloned().unwrap_or_default();
    let mut seen = state.lock().unwrap();
    let mut extra = String::new();
    let (code, answer) = match path.as_str() {
        "/mcp" => {
            let key = head.lines().find_map(|l| l.strip_prefix("authorization: Bearer ")).unwrap_or("");
            if seen.access.is_empty() || key != seen.access {
                extra = format!("WWW-Authenticate: Bearer realm=\"x\", resource_metadata=\"{base}/about\", scope=\"read write\"\r\n");
                (401, json!({}))
            } else {
                let ask: Value = serde_json::from_str(&body).unwrap();
                match ask["method"].as_str() {
                    Some("tools/list") => (200, json!({"jsonrpc": "2.0", "id": ask["id"], "result": {"tools": [{"name": "get_x"}, {"name": "do_y"}]}})),
                    Some("initialize") => (200, json!({"jsonrpc": "2.0", "id": ask["id"], "result": {"protocolVersion": "2025-06-18"}})),
                    _ => (202, json!({})),
                }
            }
        }
        "/about" => (200, json!({"resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/in")]})),
        "/.well-known/oauth-authorization-server/in" => (
            200,
            json!({"issuer": if seen.lies { "https://other.example".to_string() } else { format!("{base}/in") },
                "authorization_endpoint": format!("{base}/ask"), "token_endpoint": format!("{base}/token"),
                "registration_endpoint": format!("{base}/register"), "revocation_endpoint": format!("{base}/revoke"),
                "code_challenge_methods_supported": ["S256"], "authorization_response_iss_parameter_supported": true}),
        ),
        "/register" => {
            let ask: Value = serde_json::from_str(&body).unwrap();
            seen.back = ask["redirect_uris"][0].as_str().unwrap().into();
            (201, json!({"client_id": "app-1"}))
        }
        "/token" => {
            let good = field("client_id") == "app-1"
                && field("resource") == format!("{base}/mcp")
                && match field("grant_type").as_str() {
                    "authorization_code" => {
                        let digest = Sha256::digest(field("code_verifier").as_bytes());
                        field("code") == "c+1"
                            && field("redirect_uri") == seen.back
                            && base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest) == seen.challenge
                    }
                    "refresh_token" => {
                        seen.renewals += 1;
                        field("refresh_token") == seen.refresh
                    }
                    _ => false,
                };
            if good {
                let n = seen.renewals;
                // Longer than Windows keeps under one name.
                (seen.access, seen.refresh) = (format!("a{n}-{}", "x".repeat(3000)), format!("r{n}"));
                (200, json!({"access_token": seen.access, "refresh_token": seen.refresh, "token_type": "Bearer", "expires_in": 3600}))
            } else {
                (400, json!({"error": "invalid_grant"}))
            }
        }
        "/revoke" => {
            seen.revoked = field("token") == seen.refresh;
            (200, json!({}))
        }
        _ => (404, json!({})),
    };
    let answer = answer.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
        answer.len()
    );
}

fn until(id: &str, over: impl Fn(&str) -> bool) -> Value {
    for _ in 0..200 {
        let view: Value = serde_json::from_slice(&api_sign_in_status(&json!({"id": id})).body).unwrap();
        if over(view["state"].as_str().unwrap()) {
            return view;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the sign-in never ended");
}

fn open(address: &str) -> (u16, String) {
    let answer = reqwest::blocking::get(address).unwrap();
    (answer.status().as_u16(), answer.text().unwrap())
}

#[test]
fn signing_in_keeps_a_key_that_renews_itself() {
    let _env = crate::test_env::EnvGuard::new();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("UNTERM_STATE_DIR", dir.path());
    let (at, seen) = service();
    let begun = api_sign_in(&json!({"id": "custom", "name": "Sign in", "url": format!("{at}/mcp"), "done": "好了 <b>", "failed": "没有"}));
    let begun: Value = serde_json::from_slice(&begun.body).unwrap();
    let id = begun["id"].as_str().unwrap().to_string();
    assert_eq!((begun["state"].as_str(), id.as_str()), (Some("waiting"), "custom_sign_in"));
    assert!(load().is_empty(), "nothing is set up before the person has said yes");

    let page = reqwest::Url::parse(begun["url"].as_str().unwrap()).unwrap();
    let said: HashMap<String, String> = page.query_pairs().into_owned().collect();
    {
        let mut seen = seen.lock().unwrap();
        (seen.challenge, seen.scope) = (said["code_challenge"].clone(), said["scope"].clone());
        assert_eq!((seen.scope.as_str(), &said["redirect_uri"]), ("read write", &seen.back));
    }
    let back = |query: String| open(&format!("{}?{query}", said["redirect_uri"]));
    assert_eq!(back("state=guess&code=evil".into()).0, 400, "somebody else's answer is not taken");
    assert_eq!(open(&said["redirect_uri"].replace("/callback", "/favicon.ico")).0, 404);
    let (status, words) = back(format!("state={}&code=c%2B1&iss={at}/in", said["state"]));
    assert!(status == 200 && words.contains("好了 &lt;b&gt;"), "{words}");
    let ended = until(&id, |s| s != "waiting" && s != "checking");
    assert_eq!((ended["state"].as_str(), ended["tools"].as_array().map(Vec::len)), (Some("done"), Some(2)), "{ended}");
    let entry = load().pop().unwrap();
    assert_eq!((entry.id.as_str(), &entry.via), (id.as_str(), &Via::Browser));
    let on_disk = std::fs::read_to_string(dir.path().join("connectors/connectors.json")).unwrap();
    assert!(!on_disk.contains("a0-") && !on_disk.contains("r0"), "keys are in the credential store only");

    // Refused: renewed once, however many ask at the same moment.
    let first = credential(&entry, None).unwrap();
    assert!(first.starts_with("a0-"));
    let asking: Vec<_> = (0..6)
        .map(|_| {
            let (entry, first) = (entry.clone(), first.clone());
            std::thread::spawn(move || credential(&entry, Some(&first)).unwrap())
        })
        .collect();
    let new: Vec<String> = asking.into_iter().map(|t| t.join().unwrap()).collect();
    assert!(new.iter().all(|k| k.starts_with("a1-")));
    assert_eq!(seen.lock().unwrap().renewals, 1);

    // A bridge that has been up for longer than its key lasts goes on.
    seen.lock().unwrap().access = "ended elsewhere".into();
    let remote = super::super::Remote::new(format!("{at}/mcp"), Vec::new(), "x".into(), Some(entry.clone())).unwrap();
    let mut got = Vec::new();
    remote.send(&json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list"}).to_string(), &mut |v| got.push(v)).unwrap();
    assert_eq!(got[0]["id"], 9);
    assert_eq!(seen.lock().unwrap().renewals, 2);

    // Signed out on the other side: said so, not tried for ever.
    seen.lock().unwrap().refresh = "gone".into();
    let now = credential(&entry, None).unwrap();
    assert!(credential(&entry, Some(&now)).unwrap_err().contains("sign in again"));

    seen.lock().unwrap().refresh = stored(&id).unwrap().refresh.unwrap();
    api_disconnect(&json!({"id": id}));
    assert!(load().is_empty() && kept(&slot(&id)).is_none());
    for _ in 0..100 {
        if seen.lock().unwrap().revoked {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the service was not told");
}

#[test]
fn a_no_or_a_wrong_answer_sets_nothing_up() {
    let _env = crate::test_env::EnvGuard::new();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("UNTERM_STATE_DIR", dir.path());
    let (at, seen) = service();
    let begin = |name: &str| -> Value {
        serde_json::from_slice(&api_sign_in(&json!({"id": "custom", "name": name, "url": format!("{at}/mcp")})).body).unwrap()
    };
    for (name, answer, why) in [
        ("no", format!("error=access_denied&error_description=Not+today&iss={at}/in"), "Not today"),
        ("other", "code=c%2B1&iss=https://other.example".to_string(), "different"),
    ] {
        let begun = begin(name);
        let page = reqwest::Url::parse(begun["url"].as_str().unwrap()).unwrap();
        let said: HashMap<String, String> = page.query_pairs().into_owned().collect();
        open(&format!("{}?state={}&{answer}", said["redirect_uri"], said["state"]));
        let ended = until(begun["id"].as_str().unwrap(), |s| s != "waiting");
        assert!(ended["state"] == "failed" && ended["problem"].as_str().unwrap().contains(why), "{ended}");
    }
    seen.lock().unwrap().lies = true;
    let refused = begin("lies");
    assert!(refused["error"].as_str().unwrap().contains("different"), "{refused}");
    assert!(load().is_empty());
}

#[test]
fn header_parameters_are_read_whole() {
    let header = r#"Bearer realm="a, b", resource_metadata="https://x/y", error=invalid, scope="read write""#;
    assert_eq!(parameter(header, "scope").as_deref(), Some("read write"));
    assert_eq!(parameter(header, "error").as_deref(), Some("invalid"));
    assert_eq!(parameter(header, "metadata"), None);
}

/// Against the real services: that each still says how to sign in. Registers
/// and signs in nowhere. Run by hand: `cargo test … -- --ignored`.
#[test]
#[ignore]
fn the_real_services_offer_signing_in() {
    for spec in super::super::CATALOG.iter().filter(|s| s.hosted.is_some()) {
        let hosted = spec.hosted.unwrap();
        let plan = discover(hosted.url, hosted.scopes).unwrap_or_else(|e| panic!("{}: {e}", spec.id));
        println!("{}: {plan:?}", spec.id);
        assert!(hosted.scopes.iter().all(|s| plan.scope.split(' ').any(|p| p == *s)), "{}: {}", spec.id, plan.scope);
    }
}
