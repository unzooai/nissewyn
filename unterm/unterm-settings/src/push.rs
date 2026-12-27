//! Notifications on a paired phone, sent straight from this computer.
//!
//! A phone's browser gives the page an address at its own maker's service
//! (Apple, Google, Mozilla, Microsoft) and a key. What is sent there is
//! encrypted to that key (RFC 8291), so the service passes on what it cannot
//! read; no server of ours is involved. It is off until the person turns it
//! on, on the phone itself.
//!
//! What a notification says is kept to which task and what is wanted of the
//! person. The command, the file or the message stays in the page.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit};
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine as _;
use hmac::{Hmac, Mac};
use p256::ecdsa::signature::Signer;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;

use crate::server::Response;

/// Who a push service may ask about these messages.
const CONTACT: &str = "https://nissewyn.com";
/// Something that waits this long is worth a buzz: whoever sits at the
/// computer has answered by then.
const GRACE: Duration = Duration::from_secs(8);
const EVERY: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Subscriber {
    device_id: String,
    endpoint: String,
    p256dh: String,
    auth: String,
    /// The phone reads Chinese.
    #[serde(default)]
    zh: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// This computer's own key, by which the services know it as one sender.
    #[serde(default)]
    key: String,
    #[serde(default)]
    subscribers: Vec<Subscriber>,
    /// What was told already and still waits, so a restart does not tell it
    /// again.
    #[serde(default)]
    told: Vec<String>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> std::path::PathBuf {
    crate::remote::remote_dir().join("push.json")
}

fn load() -> Kept {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn change<T>(work: impl FnOnce(&mut Kept) -> T) -> Result<T> {
    let _one = LOCK.lock();
    let mut kept = load();
    let out = work(&mut kept);
    crate::remote::write_private_file(&path(), &serde_json::to_string_pretty(&kept)?)?;
    Ok(out)
}

// ---- the messages ---------------------------------------------------------

fn new_key() -> p256::SecretKey {
    loop {
        // Out of range once in 2^32.
        if let Ok(key) = p256::SecretKey::from_slice(&crate::remote::random_bytes::<32>()) {
            return key;
        }
    }
}

fn point(key: &p256::PublicKey) -> Vec<u8> {
    key.to_encoded_point(false).as_bytes().to_vec()
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("any length");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().to_vec()
}

/// RFC 8291: one record of `aes128gcm`, for this phone only.
fn seal(text: &[u8], phone: &[u8], auth: &[u8], ours: &p256::SecretKey, salt: &[u8; 16]) -> Result<Vec<u8>> {
    ensure!(text.len() <= 3000, "too long for a notification");
    ensure!(auth.len() == 16, "the phone's key is not one");
    let phone_key = p256::PublicKey::from_sec1_bytes(phone).map_err(|_| anyhow!("the phone's key is not one"))?;
    let (phone, us) = (point(&phone_key), point(&ours.public_key()));
    let shared = p256::ecdh::diffie_hellman(ours.to_nonzero_scalar(), phone_key.as_affine());
    let prk_key = hmac(auth, &[shared.raw_secret_bytes()]);
    let ikm = hmac(&prk_key, &[b"WebPush: info\0", &phone, &us, &[1]]);
    let prk = hmac(salt, &[&ikm]);
    let key = hmac(&prk, &[b"Content-Encoding: aes128gcm\0", &[1]]);
    let nonce = hmac(&prk, &[b"Content-Encoding: nonce\0", &[1]]);
    let mut record = text.to_vec();
    record.push(2); // the last record
    let sealed = Aes128Gcm::new_from_slice(&key[..16])
        .expect("16 bytes")
        .encrypt(&<[u8; 12]>::try_from(&nonce[..12]).expect("12 bytes").into(), record.as_ref())
        .map_err(|_| anyhow!("could not encrypt"))?;
    let mut out = salt.to_vec();
    out.extend(4096u32.to_be_bytes());
    out.push(us.len() as u8);
    out.extend(&us);
    out.extend(sealed);
    Ok(out)
}

/// RFC 8292: who sends this, signed, good for this service for twelve hours.
fn sender(key: &p256::SecretKey, audience: &str, now: u64) -> String {
    let claims = json!({"aud": audience, "exp": now + 12 * 3600, "sub": CONTACT});
    let body = format!("{}.{}", B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#), B64.encode(claims.to_string()));
    let signature: p256::ecdsa::Signature = p256::ecdsa::SigningKey::from(key).sign(body.as_bytes());
    format!("vapid t={body}.{}, k={}", B64.encode(signature.to_bytes()), B64.encode(point(&key.public_key())))
}

/// The browsers' own services, and nowhere else: the address comes from the
/// phone, and this computer calls it.
fn service_origin(endpoint: &str) -> Result<String> {
    let url = url::Url::parse(endpoint).context("not an address")?;
    let host = url.host_str().unwrap_or_default();
    let known = host == "fcm.googleapis.com"
        || host == "updates.push.services.mozilla.com"
        || ["push.apple.com", "notify.windows.com", "push.services.mozilla.com"].iter().any(|d| host.ends_with(&format!(".{d}")));
    ensure!(
        url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none() && known,
        "[unknown_push_service] this browser's notification service is not one known here: {host}"
    );
    Ok(format!("https://{host}"))
}

fn secret(kept: &str) -> Result<p256::SecretKey> {
    p256::SecretKey::from_slice(&hex::decode(kept)?).map_err(|_| anyhow!("the notification key is damaged"))
}

enum Sent {
    Yes,
    /// The phone's browser gave the address up.
    Gone,
}

fn send(key: &p256::SecretKey, to: &Subscriber, message: &Value) -> Result<Sent> {
    let audience = service_origin(&to.endpoint)?;
    let (phone, auth) = (decode(&to.p256dh)?, decode(&to.auth)?);
    let body = seal(message.to_string().as_bytes(), &phone, &auth, &new_key(), &crate::remote::random_bytes())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let reply = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(&to.endpoint)
        .header("TTL", "3600")
        .header("Urgency", "high")
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Authorization", sender(key, &audience, now))
        .body(body)
        .send()
        .map_err(|e| anyhow!("[push_unreachable] {audience}: {}", e.without_url()))?;
    match reply.status().as_u16() {
        200..=299 => Ok(Sent::Yes),
        404 | 410 => Ok(Sent::Gone),
        code => bail!("[push_refused] {audience} answered {code}"),
    }
}

/// Browsers write these without padding, some with.
fn decode(text: &str) -> Result<Vec<u8>> {
    Ok(B64.decode(text.trim_end_matches('='))?)
}

// ---- who gets them ----------------------------------------------------------

/// The phones that asked for notifications and are still paired.
pub(crate) fn device_ids() -> Vec<String> {
    let paired: Vec<String> = crate::remote::list_devices().into_iter().map(|d| d.device_id).collect();
    load().subscribers.into_iter().map(|s| s.device_id).filter(|id| paired.contains(id)).collect()
}

fn tell(words: impl Fn(bool) -> Value) -> usize {
    let kept = load();
    let paired: Vec<String> = crate::remote::list_devices().into_iter().map(|d| d.device_id).collect();
    let Ok(key) = secret(&kept.key) else { return 0 };
    let mut reached = 0;
    for to in kept.subscribers.iter().filter(|s| paired.contains(&s.device_id)) {
        match send(&key, to, &words(to.zh)) {
            Ok(Sent::Yes) => reached += 1,
            Ok(Sent::Gone) => {
                let _ = change(|k| k.subscribers.retain(|s| s.endpoint != to.endpoint));
            }
            Err(error) => log::warn!("a phone was not notified: {error:#}"),
        }
    }
    reached
}

/// POST /api/one/push from a paired phone, about itself:
/// `{op: "state" | "on" | "off" | "test", subscription?, zh?}`.
pub(crate) fn api_phone(device_id: &str, body: &[u8]) -> Response {
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let done: Result<Value> = (|| {
        match body["op"].as_str() {
            Some("on") => {
                let field = |name: &str| body["subscription"]["keys"][name].as_str().unwrap_or_default().to_string();
                let new = Subscriber {
                    device_id: device_id.to_string(),
                    endpoint: body["subscription"]["endpoint"].as_str().unwrap_or_default().to_string(),
                    p256dh: field("p256dh"),
                    auth: field("auth"),
                    zh: body["zh"] == true,
                };
                service_origin(&new.endpoint)?;
                // Keys that do not work are refused now, not at the first message.
                seal(b"{}", &decode(&new.p256dh)?, &decode(&new.auth)?, &new_key(), &[0; 16])?;
                change(|k| {
                    k.subscribers.retain(|s| s.device_id != device_id);
                    k.subscribers.push(new);
                })?;
            }
            Some("off") => forget(device_id)?,
            Some("test") => {
                let kept = load();
                let to = kept.subscribers.iter().find(|s| s.device_id == device_id).ok_or_else(|| anyhow!("[push_off] notifications are off on this phone"))?;
                let body = if to.zh { "通知能收到了。" } else { "Notifications work." };
                if let Sent::Gone = send(&secret(&kept.key)?, to, &json!({"title": unterm_protocol::product_name(), "body": body, "tag": "test"}))? {
                    forget(device_id)?;
                    bail!("[push_off] the phone's browser gave this up; turn notifications on again");
                }
            }
            Some("state") => {}
            _ => bail!("op is state, on, off or test"),
        }
        let key = change(|k| {
            if secret(&k.key).is_err() {
                k.key = hex::encode(new_key().to_bytes());
                // Addresses are tied to the key they were given for.
                k.subscribers.clear();
            }
            k.key.clone()
        })?;
        Ok(json!({
            "key": B64.encode(point(&secret(&key)?.public_key())),
            "on": load().subscribers.iter().any(|s| s.device_id == device_id),
        }))
    })();
    match done {
        Ok(value) => Response::ok_json(value),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

pub(crate) fn forget(device_id: &str) -> Result<()> {
    if load().subscribers.iter().any(|s| s.device_id == device_id) {
        change(|k| k.subscribers.retain(|s| s.device_id != device_id))?;
    }
    Ok(())
}

// ---- when -------------------------------------------------------------------

/// What to say about the things that just began to wait.
fn needs_you(items: &[Value], zh: bool) -> Value {
    let product = unterm_protocol::product_name();
    let say = |zh_text: &str, en: &str| if zh { zh_text.to_string() } else { en.to_string() };
    let (title, body) = match items {
        [one] => {
            let title = one["view"]["title"].as_str().filter(|t| !t.is_empty()).map_or(product.clone(), str::to_string);
            let body = match one["kind"].as_str() {
                Some("question") if one["source"]["type"] == "dev" => say("开发维护有一件事等你看", "Development work is waiting for you"),
                Some("question") => say("有一步要你亲手做", "A step needs you to do it by hand"),
                Some("reconcile") => say("有一步断在半路，看一眼做成了没有", "A step was cut off midway: did it happen?"),
                _ => say("在等你点头", "Waiting for your yes or no"),
            };
            (title, body)
        }
        many => (product.clone(), say(&format!("有 {} 件事在等你", many.len()), &format!("{} things are waiting for you", many.len()))),
    };
    json!({"title": title, "body": body, "tag": "needs"})
}

/// The things that have waited long enough and were not told yet. Forgets
/// what no longer waits.
fn due(items: &[Value], seen: &mut HashMap<String, Instant>, told: &mut Vec<String>, now: Instant) -> Vec<Value> {
    let id = |item: &Value| item["inbox_item_id"].as_str().unwrap_or_default().to_string();
    let waiting: Vec<String> = items.iter().map(id).collect();
    seen.retain(|key, _| waiting.contains(key));
    told.retain(|key| waiting.contains(key));
    let mut out = Vec::new();
    for item in items {
        let key = id(item);
        let first = *seen.entry(key.clone()).or_insert(now);
        if !told.contains(&key) && now.duration_since(first) >= GRACE {
            told.push(key);
            out.push(item.clone());
        }
    }
    out
}

/// What the development work came to in a day.
pub(crate) fn digest(done: u64, pulls: u64, waiting: u64) {
    if device_ids().is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("phone-push".into()).spawn(move || {
        tell(|zh| {
            let body = if zh {
                format!("完成 {done} 件，草稿 PR {pulls} 个，等你看 {waiting} 件")
            } else {
                format!("{done} done, {pulls} draft pull requests, {waiting} waiting for you")
            };
            json!({"title": unterm_protocol::product_name(), "body": body, "tag": "digest"})
        })
    });
}

/// A task that ran on its own has something to say, and did not ask to be
/// kept for later.
pub(crate) fn finished(title: &str, well: bool) {
    if device_ids().is_empty() {
        return;
    }
    let title = title.to_string();
    let _ = std::thread::Builder::new().name("phone-push".into()).spawn(move || {
        tell(|zh| {
            let body = match (well, zh) {
                (true, true) => "有新结果",
                (true, false) => "Has something new for you",
                (false, true) => "这次没做成",
                (false, false) => "Did not work this time",
            };
            json!({"title": title, "body": body, "tag": format!("done-{title}")})
        })
    });
}

pub(crate) fn start() {
    let _ = std::thread::Builder::new().name("phone-notify".into()).spawn(|| {
        let mut seen = HashMap::new();
        loop {
            std::thread::sleep(EVERY);
            if device_ids().is_empty() || !crate::remote::load_or_init_config().enabled {
                continue;
            }
            let before = load().told;
            let mut told = before.clone();
            let new = due(&crate::inbox::items(), &mut seen, &mut told, Instant::now());
            if told != before {
                let _ = change(|k| k.told = told);
            }
            if !new.is_empty() {
                tell(|zh| needs_you(&new, zh));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(text: &str) -> Vec<u8> {
        decode(text).unwrap()
    }

    /// The worked example of RFC 8291, section 5.
    #[test]
    fn a_message_is_sealed_as_the_standard_shows() {
        let ours = p256::SecretKey::from_slice(&b("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")).unwrap();
        let sealed = seal(
            b"When I grow up, I want to be a watermelon",
            &b("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"),
            &b("BTBZMqHH6r4Tts7J_aSIgg"),
            &ours,
            &b("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap(),
        )
        .unwrap();
        assert_eq!(
            B64.encode(sealed),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn the_sender_is_signed_for_one_service_and_not_for_long() {
        use p256::ecdsa::signature::Verifier;
        let key = new_key();
        let header = sender(&key, "https://web.push.apple.com", 1000);
        let (token, public) = header.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
        assert_eq!(b(public), point(&key.public_key()));
        let (body, signature) = token.rsplit_once('.').unwrap();
        let signature = p256::ecdsa::Signature::from_slice(&b(signature)).unwrap();
        p256::ecdsa::VerifyingKey::from(key.public_key()).verify(body.as_bytes(), &signature).unwrap();
        let claims: Value = serde_json::from_slice(&b(body.split_once('.').unwrap().1)).unwrap();
        assert_eq!((&claims["aud"], &claims["exp"]), (&json!("https://web.push.apple.com"), &json!(1000 + 12 * 3600)));
    }

    #[test]
    fn a_phone_cannot_send_this_computer_anywhere_else() {
        for good in [
            "https://fcm.googleapis.com/fcm/send/abc",
            "https://web.push.apple.com/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/abc",
            "https://wns2-par02p.notify.windows.com/w/?token=abc",
        ] {
            assert!(service_origin(good).is_ok(), "{good}");
        }
        for bad in [
            "http://fcm.googleapis.com/fcm/send/abc",
            "https://127.0.0.1/x",
            "https://fcm.googleapis.com:9399/x",
            "https://me@fcm.googleapis.com/x",
            "https://fcm.googleapis.com.evil.example/x",
            "https://evilpush.apple.com/x",
            "https://router.local/x",
            "",
        ] {
            assert!(service_origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_waits_is_told_once_and_not_at_once() {
        let item = |id: &str| json!({"inbox_item_id": id, "kind": "approval", "view": {"title": "Shop"}});
        let (mut seen, mut told, start) = (HashMap::new(), Vec::new(), Instant::now());
        assert!(due(&[item("a")], &mut seen, &mut told, start).is_empty(), "someone at the computer may answer");
        assert_eq!(due(&[item("a")], &mut seen, &mut told, start + GRACE).len(), 1);
        assert!(due(&[item("a"), item("b")], &mut seen, &mut told, start + GRACE * 2).is_empty(), "told already");
        // Answered before its time: never told.
        assert!(due(&[], &mut seen, &mut told, start + GRACE * 4).is_empty());
        assert!(told.is_empty() && seen.is_empty());
        // After a restart it is still told only once.
        let mut kept = vec!["a".to_string()];
        assert!(due(&[item("a")], &mut HashMap::from([("a".to_string(), start)]), &mut kept, start + GRACE).is_empty());
    }

    #[test]
    fn a_notification_names_the_task_and_not_the_command() {
        let item = json!({"inbox_item_id": "a", "kind": "approval", "view": {"title": "Shop", "detail": "curl -H 'key: s3cret'"}});
        let said = needs_you(&[item.clone()], false);
        assert_eq!((&said["title"], &said["body"]), (&json!("Shop"), &json!("Waiting for your yes or no")));
        assert!(!said.to_string().contains("s3cret"));
        assert_eq!(needs_you(&[item.clone(), item], true)["body"], "有 2 件事在等你");
    }
}
