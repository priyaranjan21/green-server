//! Docker, Podman and Kubernetes (k3s), installed inside a server.
use crate::{Error, Result, pending::Component, servers::Output};

pub const NAMES: [&str; 3] = ["docker", "podman", "k3s"];

/// Prints one "name version" line for each tool that is installed.
pub const VERSIONS: &str = "docker --version 2>/dev/null | sed -E 's/.*version ([^, ]+).*/docker \\1/'; \
    podman --version 2>/dev/null | sed -E 's/.*version /podman /'; \
    k3s --version 2>/dev/null | sed -nE 's/^k3s version ([^ ]+).*/k3s \\1/p'";

const APT: &str = "export DEBIAN_FRONTEND=noninteractive; \
    apt-get -q -o DPkg::Lock::Timeout=300 update && \
    apt-get -q -y -o DPkg::Lock::Timeout=300 install";

/// A script for root. It ends only when the tool really works.
pub fn script(name: &str) -> Result<String> {
    Ok(match name {
        "docker" => format!(
            "set -e; {APT} docker.io docker-compose-v2; usermod -aG docker ubuntu; \
             systemctl enable --now docker; docker info >/dev/null"
        ),
        "podman" => format!("set -e; {APT} podman; podman info >/dev/null"),
        "k3s" => include_str!("k3s.sh").to_owned(),
        _ => {
            return Err(Error::new(
                "unknown_component",
                "This tool is not in the list.",
                name,
            ));
        }
    })
}

pub fn parse(output: &Output) -> Vec<Component> {
    let text = String::from_utf8_lossy(&output.stdout);
    NAMES
        .into_iter()
        .map(|name| {
            let version = text
                .lines()
                .filter_map(|line| line.trim().split_once(' '))
                .find(|(found, _)| *found == name)
                .map(|(_, version)| version.to_owned());
            Component {
                name: name.into(),
                installed: version.is_some(),
                version,
                installing: false,
                error: None,
            }
        })
        .collect()
}
