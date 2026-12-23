//! A person's own domain on Cloudflare. Signing in gives a key for one domain. That
//! key stays on this computer, encrypted. A server only gets a key for its own
//! tunnel, and that key is replaced each time the address goes live.
use super::{
    Job, Tunnel,
    cloudflare::{Cloudflare, Named},
    failed, held,
};
use crate::{
    Error, Result, download,
    pending::{Account, Provider},
    secret,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SIGN_IN: &str = "https://dash.cloudflare.com/argotunnel?aud=&callback=";
const STORE: &str = "https://login.cloudflareaccess.org/";
const SIGN_IN_LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    zone: String,
    account: String,
    token: String,
    /// The tunnel of each address that was made here.
    #[serde(default)]
    tunnels: BTreeMap<String, String>,
}

#[derive(Default)]
struct Attempt {
    number: u64,
    page: Option<String>,
    error: Option<Error>,
}

struct Inner {
    file: PathBuf,
    api: String,
    agent: ureq::Agent,
    attempt: Mutex<Attempt>,
    /// Addresses in use. One address cannot lead to two servers.
    busy: Mutex<BTreeSet<String>>,
    /// Held while the saved file is read and changed.
    saving: Mutex<()>,
}

pub struct Domain {
    inner: Arc<Inner>,
    carrier: Arc<Cloudflare>,
}

fn sign_in_failed(detail: impl ToString) -> Error {
    Error::new(
        "sign_in",
        "Signing in to Cloudflare did not work.",
        super::readable(&detail.to_string()),
    )
}

/// 32 unguessable bytes. Two random UUIDs hold 244 random bits.
fn random() -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes
}

fn base64(bytes: &[u8], last: &[u8; 2]) -> String {
    let letter = |index: u32| match index {
        0..26 => (b'A' + index as u8) as char,
        26..52 => (b'a' + index as u8 - 26) as char,
        52..62 => (b'0' + index as u8 - 52) as char,
        _ => last[index as usize - 62] as char,
    };
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let number = part
            .iter()
            .chain([0, 0].iter())
            .take(3)
            .fold(0u32, |sum, byte| sum << 8 | u32::from(*byte));
        for place in 0..4 {
            text.push(if place <= part.len() {
                letter(number >> (18 - 6 * place) & 63)
            } else {
                '='
            });
        }
    }
    text
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let (mut bytes, mut sum, mut bits) = (Vec::new(), 0u32, 0);
    for letter in text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
    {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        sum = sum << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((sum >> bits) as u8);
            sum &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

/// Reads the key out of the certificate file that Cloudflare hands over.
fn parse_certificate(text: &str) -> Option<Saved> {
    let (_, rest) = text.split_once("-----BEGIN ARGO TUNNEL TOKEN-----")?;
    let (body, _) = rest.split_once("-----END ARGO TUNNEL TOKEN-----")?;
    let found: Value = serde_json::from_slice(&from_base64(body)?).ok()?;
    let part = |name: &str| Some(found[name].as_str()?.to_owned()).filter(|text| plain(text));
    Some(Saved {
        zone: part("zoneID")?,
        account: part("accountID")?,
        token: found["apiToken"].as_str()?.to_owned(),
        tunnels: BTreeMap::new(),
    })
}

/// Safe as one part of a web address.
fn plain(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn check_address(address: &str) -> Result<()> {
    let labels: Vec<&str> = address.split('.').collect();
    let valid = address.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    if valid {
        return Ok(());
    }
    Err(Error::new(
        "address",
        "Enter an address in your domain, such as shop.example.com.",
        address,
    ))
}

impl Inner {
    fn load(&self) -> Option<Saved> {
        let sealed = fs::read(&self.file).ok()?;
        serde_json::from_slice(&secret::open(&sealed).ok()?).ok()
    }

    fn save(&self, saved: &Saved) -> Result<()> {
        serde_json::to_vec(saved)
            .map_err(std::io::Error::from)
            .and_then(|text| secret::seal(&text))
            .and_then(|sealed| {
                if let Some(folder) = self.file.parent() {
                    fs::create_dir_all(folder)?;
                }
                crate::write_whole(&self.file, &sealed)
            })
            .map_err(|error| Error::new("disk", "The sign-in could not be saved.", error))
    }

    /// One call to Cloudflare's API. An error has the HTTP status in front.
    fn call(
        &self,
        saved: &Saved,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> std::result::Result<Value, (u16, String)> {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.api))
            .header("Authorization", format!("Bearer {}", saved.token))
            .header("Accept", "application/json;version=1")
            .header("Content-Type", "application/json")
            .body(body.map(Value::to_string).unwrap_or_default())
            .map_err(|error| (0, error.to_string()))?;
        let request = self
            .agent
            .configure_request(request)
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .timeout_global(Some(Duration::from_secs(30)))
            .build();
        let mut answer = self
            .agent
            .run(request)
            .map_err(|error| (0, error.to_string()))?;
        let status = answer.status().as_u16();
        let text = answer
            .body_mut()
            .read_to_vec()
            .map_err(|error| (status, error.to_string()))?;
        let found: Value = serde_json::from_slice(&text).unwrap_or_default();
        if (200..300).contains(&status) && found["success"] != false {
            return Ok(found["result"].clone());
        }
        let reasons: Vec<&str> = found["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|error| error["message"].as_str())
            .collect();
        Err((status, format!("{status}: {}", reasons.join("; "))))
    }

    /// Prepares the address and returns what the server needs to carry it.
    fn prepare(&self, address: &str) -> Result<Named> {
        let _one_at_a_time = held(&self.saving);
        let refused = |(_, detail): (u16, String)| failed(detail);
        let mut saved = self.load().ok_or_else(|| {
            Error::new("account", "Connect your Cloudflare account first.", address)
        })?;
        // Not every key may read the domain's name. The check after routing remains.
        if let Ok(zone) = self.call(&saved, "GET", &format!("/zones/{}", saved.zone), None)
            && let Some(name) = zone["name"].as_str()
        {
            belongs(address, name)?;
        }
        let key = base64(&random(), b"+/");
        let tunnels = format!("/accounts/{}/cfd_tunnel", saved.account);
        let mut tunnel = saved.tunnels.get(address).cloned();
        if let Some(id) = &tunnel {
            // A new key makes the last one useless, wherever a copy of it may be.
            let body = json!({ "tunnel_secret": key });
            match self.call(&saved, "PATCH", &format!("{tunnels}/{id}"), Some(&body)) {
                Ok(_) => {}
                Err((404, _)) => tunnel = None,
                Err(error) => return Err(refused(error)),
            }
        }
        let id = match tunnel {
            Some(id) => id,
            None => {
                let name = format!("green-server-{}", uuid::Uuid::new_v4().simple());
                let body = json!({ "name": name, "tunnel_secret": key, "config_src": "local" });
                let made = self
                    .call(&saved, "POST", &tunnels, Some(&body))
                    .map_err(refused)?;
                let id = made["id"].as_str().filter(|id| plain(id));
                let id = id.ok_or_else(|| failed("no tunnel id"))?.to_owned();
                saved.tunnels.insert(address.to_owned(), id.clone());
                self.save(&saved)?;
                id
            }
        };
        // Never overwrites: the address may already lead to a website of theirs.
        let body = json!({
            "type": "dns", "user_hostname": address, "overwrite_existing": false,
        });
        let path = format!("/zones/{}/tunnels/{id}/routes", saved.zone);
        let route = self
            .call(&saved, "PUT", &path, Some(&body))
            .map_err(|(_, detail)| {
                Error::new(
                    "address",
                    "Cloudflare did not accept this address. If it already leads somewhere, \
                     remove its DNS record at Cloudflare or choose another address.",
                    super::readable(&detail),
                )
            })?;
        if let Some(name) = route["name"].as_str()
            && name != address
        {
            return Err(Error::new(
                "address",
                "This address is not in the domain that you connected.",
                format!("Cloudflare made {name} instead. Remove it in your DNS settings."),
            ));
        }
        Ok(Named {
            address: address.to_owned(),
            credentials: json!({
                "AccountTag": saved.account, "TunnelSecret": key, "TunnelID": id,
            })
            .to_string(),
            tunnel: id,
        })
    }

    /// Takes back an address that was made here: its name first, then its tunnel. The
    /// name goes only if it still leads to the tunnel that was made for it.
    fn remove(&self, address: &str) -> Result<()> {
        let _one_at_a_time = held(&self.saving);
        let mut saved = self.load().unwrap_or_default();
        let Some(id) = saved.tunnels.get(address).cloned() else {
            return Err(Error::new(
                "address",
                "Green Server did not make this address, so it does not remove it.",
                address,
            ));
        };
        let refused = |(_, detail): (u16, String)| {
            Error::new(
                "remove_address",
                "The address could not be removed. You can delete its DNS record at Cloudflare.",
                super::readable(&detail),
            )
        };
        let records = format!("/zones/{}/dns_records", saved.zone);
        let found = self
            .call(&saved, "GET", &format!("{records}?name={address}"), None)
            .map_err(refused)?;
        let leads_to = format!("{id}.cfargotunnel.com");
        for record in found.as_array().into_iter().flatten() {
            let made_here = record["type"] == "CNAME"
                && record["name"] == address
                && record["content"] == leads_to.as_str();
            if let Some(record) = record["id"].as_str().filter(|id| made_here && plain(id)) {
                match self.call(&saved, "DELETE", &format!("{records}/{record}"), None) {
                    Ok(_) | Err((404, _)) => {}
                    Err(error) => return Err(refused(error)),
                }
            }
        }
        let tunnel = format!("/accounts/{}/cfd_tunnel/{id}?cascade=true", saved.account);
        match self.call(&saved, "DELETE", &tunnel, None) {
            Ok(_) | Err((404, _)) => {}
            Err(error) => return Err(refused(error)),
        }
        saved.tunnels.remove(address);
        self.save(&saved)
    }

    fn wait_for_sign_in(&self, number: u64, key: &str) {
        let started = Instant::now();
        let current = || held(&self.attempt).number == number;
        let result = loop {
            if !current() {
                return;
            }
            if started.elapsed() > SIGN_IN_LIMIT {
                break Err(sign_in_failed("nobody signed in within 15 minutes"));
            }
            // The answer is not there until the person has finished.
            let answer = self.agent.get(format!("{STORE}{key}")).call();
            if let Ok(mut answer) = answer
                && answer.status() == 200
                && let Ok(text) = answer.body_mut().read_to_string()
                && !text.is_empty()
            {
                break parse_certificate(&text)
                    .ok_or_else(|| sign_in_failed("the answer was not understood"));
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        let _one_at_a_time = held(&self.saving);
        let mut attempt = held(&self.attempt);
        if attempt.number != number {
            return;
        }
        attempt.page = None;
        attempt.error = result.and_then(|saved| self.save(&saved)).err();
    }
}

fn belongs(address: &str, zone: &str) -> Result<()> {
    if address == zone || address.ends_with(&format!(".{zone}")) {
        return Ok(());
    }
    Err(Error::new(
        "address",
        format!("Choose an address that ends in {zone}."),
        address,
    ))
}

impl Domain {
    pub fn new(folder: PathBuf, carrier: Arc<Cloudflare>) -> Self {
        Self {
            inner: Arc::new(Inner {
                file: folder.join("cloudflare-account.bin"),
                api: "https://api.cloudflare.com/client/v4".into(),
                agent: download::agent(),
                attempt: Mutex::default(),
                busy: Mutex::default(),
                saving: Mutex::default(),
            }),
            carrier,
        }
    }
}

impl Tunnel for Domain {
    fn about(&self) -> Provider {
        Provider {
            id: "cloudflare-domain",
            name: "Your own domain (Cloudflare)",
            terms: "https://www.cloudflare.com/website-terms/",
            privacy: "https://www.cloudflare.com/privacypolicy/",
            invitations: false,
            needs_account: true,
            devices: None,
            own_address: true,
            cost: "Free. You need a domain that uses Cloudflare",
            warning: Some(
                "Signing in lets Green Server manage tunnels and DNS records for the domain \
                 you choose. That key stays encrypted on this computer.",
            ),
        }
    }

    fn connect(&self) -> Result<String> {
        if self.inner.load().is_some() {
            return Err(sign_in_failed("an account is already connected"));
        }
        let key = base64(&random(), b"-_");
        let page = format!(
            "{SIGN_IN}{}",
            format!("{STORE}{key}")
                .replace(':', "%3A")
                .replace('/', "%2F")
                .replace('=', "%3D")
        );
        let number = {
            let mut attempt = held(&self.inner.attempt);
            attempt.number += 1;
            attempt.page = Some(page.clone());
            attempt.error = None;
            attempt.number
        };
        let inner = self.inner.clone();
        std::thread::spawn(move || inner.wait_for_sign_in(number, &key));
        Ok(page)
    }

    fn account(&self) -> Account {
        let attempt = held(&self.inner.attempt);
        Account {
            connected: self.inner.load().is_some(),
            visit: attempt.page.clone(),
            error: attempt.error.clone(),
        }
    }

    fn disconnect(&self) -> Result<()> {
        {
            let mut attempt = held(&self.inner.attempt);
            attempt.number += 1;
            attempt.page = None;
            attempt.error = None;
        }
        let _one_at_a_time = held(&self.inner.saving);
        if !held(&self.inner.busy).is_empty() {
            return Err(Error::new(
                "live",
                "Take your own addresses offline first.",
                "",
            ));
        }
        if let Some(mut saved) = self.inner.load() {
            for (address, id) in saved.tunnels.clone() {
                let path = format!("/accounts/{}/cfd_tunnel/{id}?cascade=true", saved.account);
                match self.inner.call(&saved, "DELETE", &path, None) {
                    Ok(_) | Err((404, _)) => {}
                    Err((_, detail)) => {
                        return Err(Error::new(
                            "sign_out",
                            "Cloudflare could not be reached, so your account is still connected.",
                            detail,
                        ));
                    }
                }
                saved.tunnels.remove(&address);
                self.inner.save(&saved)?;
            }
        }
        match fs::remove_file(&self.inner.file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::new(
                "disk",
                "The sign-in could not be removed.",
                error,
            )),
            _ => Ok(()),
        }
    }

    fn addresses(&self) -> Vec<String> {
        let saved = self.inner.load().unwrap_or_default();
        saved.tunnels.into_keys().collect()
    }

    fn remove_address(&self, address: &str) -> Result<()> {
        check_address(address)?;
        // Taken meanwhile, so that it cannot go live in between.
        if !held(&self.inner.busy).insert(address.to_owned()) {
            return Err(Error::new(
                "live",
                "Take this address offline first.",
                address,
            ));
        }
        let result = self.inner.remove(address);
        held(&self.inner.busy).remove(address);
        result
    }

    fn run(&self, job: &Job) -> Result<()> {
        let address = job.address.as_deref().unwrap_or_default();
        check_address(address)?;
        if !held(&self.inner.busy).insert(address.to_owned()) {
            return Err(Error::new(
                "address",
                "This address already leads to another app.",
                address,
            ));
        }
        let result = self
            .inner
            .prepare(address)
            .and_then(|named| self.carrier.carry(job, Some(&named)));
        held(&self.inner.busy).remove(address);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn a_certificate_and_addresses_are_checked() {
        let body = base64(
            br#"{"zoneID":"z1","accountID":"a1","apiToken":"t+/1"}"#,
            b"+/",
        );
        let text =
            format!("-----BEGIN ARGO TUNNEL TOKEN-----\n{body}\n-----END ARGO TUNNEL TOKEN-----\n");
        let saved = parse_certificate(&text).unwrap();
        assert_eq!((saved.zone.as_str(), saved.token.as_str()), ("z1", "t+/1"));
        assert!(parse_certificate("<html>").is_none());
        for length in 0..40 {
            let bytes: Vec<u8> = (0..length).map(|n: u8| n.wrapping_mul(37)).collect();
            assert_eq!(from_base64(&base64(&bytes, b"+/")).unwrap(), bytes);
        }
        assert_eq!(base64(b"ab?>", b"-_"), "YWI_Pg==");
        for bad in [
            "",
            "localhost",
            "a..com",
            "-a.com",
            "A.com",
            "a.com/x",
            "a b.com",
        ] {
            assert!(check_address(bad).is_err(), "{bad}");
        }
        assert!(check_address("shop.example.com").is_ok());
        assert!(belongs("shop.example.com", "example.com").is_ok());
        assert!(belongs("badexample.com", "example.com").is_err());
    }

    /// A local stand-in for Cloudflare's API. It answers in order and keeps what it
    /// was asked. It shows what the engine asks for, not what Cloudflare would do.
    fn stand_in(
        answers: Vec<(u16, &'static str)>,
    ) -> (Inner, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for (status, body) in answers {
                let (mut client, _) = listener.accept().unwrap();
                let mut text = Vec::new();
                loop {
                    let mut buffer = [0; 4096];
                    let count = client.read(&mut buffer).unwrap();
                    text.extend(&buffer[..count]);
                    let all = String::from_utf8_lossy(&text).to_ascii_lowercase();
                    let Some((head, rest)) = all.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .map_or(0, |length| length.parse().unwrap());
                    if rest.len() >= length {
                        break;
                    }
                }
                write!(
                    client,
                    "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                asked.push(String::from_utf8(text).unwrap());
            }
            asked
        });
        let folder = std::env::temp_dir().join(format!("green-{}", uuid::Uuid::new_v4()));
        let inner = Inner {
            file: folder.join("account.bin"),
            api,
            agent: ureq::Agent::new_with_defaults(),
            attempt: Mutex::default(),
            busy: Mutex::default(),
            saving: Mutex::default(),
        };
        inner
            .save(&Saved {
                zone: "z1".into(),
                account: "a1".into(),
                token: "account-key".into(),
                tunnels: BTreeMap::new(),
            })
            .unwrap();
        (inner, asked)
    }

    #[test]
    fn a_server_gets_a_new_tunnel_key_and_never_the_account_key() {
        const ZONE: (u16, &str) = (200, r#"{"success":true,"result":{"name":"example.com"}}"#);
        const DONE: (u16, &str) = (
            200,
            r#"{"success":true,"result":{"id":"t1","name":"shop.example.com"}}"#,
        );
        let (inner, asked) = stand_in(vec![ZONE, DONE, DONE, ZONE, DONE, DONE]);
        let first = inner.prepare("shop.example.com").unwrap();
        let second = inner.prepare("shop.example.com").unwrap();
        let asked = asked.join().unwrap();
        let _ = fs::remove_dir_all(inner.file.parent().unwrap());
        let starts: Vec<&str> = asked
            .iter()
            .map(|text| text.lines().next().unwrap())
            .collect();
        assert_eq!(
            starts,
            [
                "GET /zones/z1 HTTP/1.1",
                "POST /accounts/a1/cfd_tunnel HTTP/1.1",
                "PUT /zones/z1/tunnels/t1/routes HTTP/1.1",
                "GET /zones/z1 HTTP/1.1",
                "PATCH /accounts/a1/cfd_tunnel/t1 HTTP/1.1",
                "PUT /zones/z1/tunnels/t1/routes HTTP/1.1",
            ]
        );
        for route in [&asked[2], &asked[5]] {
            assert!(route.contains(r#""overwrite_existing":false"#), "{route}");
        }
        assert_ne!(first.credentials, second.credentials);
        assert!(!second.credentials.contains("account-key"));
    }

    #[test]
    fn only_a_name_that_was_made_here_is_removed() {
        const DONE: (u16, &str) = (200, r#"{"success":true,"result":{"id":"x"}}"#);
        let own = |inner: &Inner| {
            let mut saved = inner.load().unwrap();
            saved.tunnels.insert("shop.example.com".into(), "t1".into());
            inner.save(&saved).unwrap();
        };
        let asked_for = |asked: Vec<String>| -> Vec<String> {
            let first = asked.iter().map(|text| text.lines().next().unwrap());
            first.map(str::to_owned).collect()
        };
        const LIST: &str = "GET /zones/z1/dns_records?name=shop.example.com HTTP/1.1";
        const TUNNEL: &str = "DELETE /accounts/a1/cfd_tunnel/t1?cascade=true HTTP/1.1";
        // Next to it: a text record, another name, and a name that leads elsewhere.
        let list = r#"{"success":true,"result":[
            {"id":"r1","type":"TXT","name":"shop.example.com","content":"t1.cfargotunnel.com"},
            {"id":"r2","type":"CNAME","name":"www.example.com","content":"t1.cfargotunnel.com"},
            {"id":"r3","type":"CNAME","name":"shop.example.com","content":"t2.cfargotunnel.com"},
            {"id":"r4","type":"CNAME","name":"shop.example.com","content":"t1.cfargotunnel.com"}]}"#;
        let (inner, asked) = stand_in(vec![(200, list), DONE, DONE]);
        own(&inner);
        assert_eq!(inner.remove("www.example.com").unwrap_err().code, "address");
        inner.remove("shop.example.com").unwrap();
        assert!(inner.load().unwrap().tunnels.is_empty());
        let record = "DELETE /zones/z1/dns_records/r4 HTTP/1.1";
        assert_eq!(asked_for(asked.join().unwrap()), [LIST, record, TUNNEL]);
        let _ = fs::remove_dir_all(inner.file.parent().unwrap());

        // A key without the right to change names: nothing is forgotten.
        let no = r#"{"success":false,"errors":[{"message":"Authentication error"}]}"#;
        let (inner, asked) = stand_in(vec![(403, no)]);
        own(&inner);
        let error = inner.remove("shop.example.com").unwrap_err();
        assert_eq!(error.code, "remove_address");
        assert!(error.detail.contains("Authentication error"));
        assert_eq!(inner.load().unwrap().tunnels.len(), 1);
        asked.join().unwrap();
        let _ = fs::remove_dir_all(inner.file.parent().unwrap());
    }

    #[test]
    fn an_address_that_is_taken_or_foreign_is_refused() {
        const NO: (u16, &str) = (403, r#"{"success":false,"errors":[]}"#);
        const MADE: (u16, &str) = (200, r#"{"success":true,"result":{"id":"t1"}}"#);
        let taken = r#"{"success":false,"errors":[{"message":"record already exists"}]}"#;
        let (inner, asked) = stand_in(vec![NO, MADE, (400, taken)]);
        let error = inner.prepare("www.example.com").err().unwrap();
        assert_eq!(error.code, "address");
        assert!(error.detail.contains("record already exists"));
        asked.join().unwrap();
        let _ = fs::remove_dir_all(inner.file.parent().unwrap());

        let zone = r#"{"success":true,"result":{"name":"example.com"}}"#;
        let (inner, asked) = stand_in(vec![(200, zone)]);
        assert!(inner.prepare("www.other.org").is_err());
        assert_eq!(asked.join().unwrap().len(), 1);
        let _ = fs::remove_dir_all(inner.file.parent().unwrap());
    }
}
