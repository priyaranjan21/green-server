//! Tailscale Funnel: a permanent address that belongs to a person's own account.
use super::{Job, Tunnel, door_numbers, failed, held, last_words, lines, readable, tool::Tool};
use crate::{Error, Result, backend::Machine, guest, pending::Provider, proxy};
use std::{
    path::PathBuf,
    process::Child,
    sync::{Mutex, atomic::AtomicBool},
};

/// Sign-in, relays, and the certificate for the person's own address.
const NAMES: &[&str] = &[".tailscale.com", "acme-v02.api.letsencrypt.org"];

/// Where a person sees and removes their devices.
const DEVICES: &str = "https://login.tailscale.com/admin/machines";

pub struct Tailscale {
    tool: Tool,
    filter: Mutex<Option<u16>>,
}

impl Tailscale {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            tool: Tool {
                folder,
                file: "tailscale_1.106.6_amd64.tgz",
                url: "https://pkgs.tailscale.com/stable/tailscale_1.106.6_amd64.tgz",
                sha256: "c5913f5e0ffe507759df6bdc318c6668b808dd798dd48ccdb085403c3b702eb7",
                loading: Mutex::default(),
            },
            filter: Mutex::default(),
        }
    }

    /// Starts the script in a server, for a port or, with "out", to sign out.
    fn script(
        &self,
        machine: &Machine,
        id: &str,
        port: &str,
        closed: &AtomicBool,
    ) -> Result<Child> {
        let archive = self.tool.place(machine, id, closed)?;
        let web = {
            let mut filter = held(&self.filter);
            match *filter {
                Some(port) => port,
                None => *filter.insert(proxy::start(Some(NAMES))?),
            }
        };
        let [inside] = door_numbers();
        let name = format!("green-{id}");
        let argv = [
            "sudo",
            "bash",
            "-c",
            include_str!("tailscale.sh"),
            "tailscale.sh",
            &archive,
            port,
            &inside.to_string(),
            &name,
        ];
        guest::with_doors(machine, id, &[(inside, web)], &argv, "").map_err(failed)
    }
}

/// The page that a person has to open, if this line of output names one.
fn page(line: &str) -> Option<&str> {
    let start = line.find("https://login.tailscale.com/")?;
    line[start..]
        .split(|c: char| c == '"' || c.is_whitespace())
        .next()
}

/// The browser was signed in with one account, and the person chose another one.
/// Tailscale's answer names both accounts, so it is not shown or kept.
fn two_accounts(words: &[String]) -> Option<Error> {
    let text = words.join(" ").to_ascii_lowercase();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let both =
        text.contains("logged into tailnet") && text.contains("attempted to log into tailnet");
    both.then(|| {
        Error::new(
            "sign_in",
            "Two different Tailscale accounts were used. Try again with the same account on \
             every page.",
            "",
        )
    })
}

/// The public address, if this line of output names one.
fn public_address(line: &str) -> Option<&str> {
    let host = line.trim().strip_prefix("https://")?.trim_end_matches('/');
    let valid = host.ends_with(".ts.net")
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b));
    valid.then(|| line.trim().trim_end_matches('/'))
}

impl Tunnel for Tailscale {
    fn about(&self) -> Provider {
        Provider {
            id: "tailscale",
            name: "Tailscale",
            terms: "https://tailscale.com/terms",
            privacy: "https://tailscale.com/privacy-policy",
            invitations: false,
            needs_account: true,
            devices: Some(DEVICES),
            own_address: false,
            cost: "Free for personal use",
            warning: Some(
                "This server joins your Tailscale network. If someone breaks into it, \
                 they may be able to reach your other Tailscale devices.",
            ),
        }
    }

    fn run(&self, job: &Job) -> Result<()> {
        let port = job.port.to_string();
        let mut process = self.script(&job.machine, &job.id, &port, &job.shared.closed)?;
        let output = process.stderr.take().ok_or_else(|| failed("no output"))?;
        if !job.shared.started(process) {
            return Ok(());
        }
        let mut words = Vec::new();
        for line in lines(output) {
            if let Some(page) = page(&line) {
                // From here on the person may sign in, so the account is remembered.
                (job.account)();
                job.shared.needs_visit(page.to_owned());
            } else if let Some(url) = public_address(&line) {
                job.shared.has_address(url.to_owned());
                job.connected();
            } else {
                words.push(line);
            }
        }
        Err(two_accounts(&words).unwrap_or_else(|| last_words(&words)))
    }

    fn sign_out(&self, machine: &Machine, id: &str) -> Result<()> {
        let mut process = self.script(machine, id, "out", &AtomicBool::new(false))?;
        let output = process.stderr.take().ok_or_else(|| failed("no output"))?;
        // The input stays open meanwhile, because the script ends without it.
        let words: Vec<String> = lines(output).collect();
        let done = process.wait().map_err(failed)?.success();
        if done && words.iter().any(|line| line == "Signed out.") {
            return Ok(());
        }
        Err(Error::new(
            "sign_out",
            format!("Tailscale could not be reached. Remove this server yourself at {DEVICES}."),
            readable(&words.join("\n")),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_accounts_are_recognised() {
        let words = |text: &str| vec!["starting".to_owned(), text.to_owned()];
        let answer = "httperror: 400: <html><body><p>While you were logged into tailnet \
                      a@example.com, you attempted to log\n into tailnet b@example.com, which \
                      does not exist.</p></body></html>";
        let error = two_accounts(&words(answer)).unwrap();
        assert_eq!(error.code, "sign_in");
        assert!(!error.to_string().contains("example.com"));
        // The words of a real answer on 23 December 2026, without the account names.
        let real = "httperror{400, \"While you were logged into tailnet \"A\", you attempted to \
                    log into tailnet \"B\", which does not exist. If you intended to create a \
                    new tailnet, please try the operation again.\"}";
        assert!(two_accounts(&words(real)).is_some());
        assert!(two_accounts(&words(&real.replace('"', "\\\""))).is_some());
        assert!(two_accounts(&words("You are not logged into tailnet a.")).is_none());
    }

    #[test]
    fn pages_and_addresses_are_found_in_the_output() {
        assert_eq!(
            page("  \"AuthURL\": \"https://login.tailscale.com/a/0123\","),
            Some("https://login.tailscale.com/a/0123")
        );
        assert_eq!(
            page("         https://login.tailscale.com/f/funnel?node=n1"),
            Some("https://login.tailscale.com/f/funnel?node=n1")
        );
        assert_eq!(page("https://login.tailscale.com.example/a"), None);
        assert_eq!(
            public_address("https://green-1.tail0abc.ts.net/"),
            Some("https://green-1.tail0abc.ts.net")
        );
        assert_eq!(public_address("https://ts.net.example.com/"), None);
        assert_eq!(public_address("|-- proxy http://127.0.0.1:3000"), None);
    }
}
