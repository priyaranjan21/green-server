//! Docker, Podman, Kubernetes and files inside one server.
//! The window sends names and choices. Only this file decides which programs run,
//! and arguments are passed as a list, so nothing typed in the window reaches a shell.
use crate::review::Review;
use engine::{Engine, Error, Result, pending::Protocol};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const TEXT_LIMIT: usize = 1024 * 1024;

/// One server, and the engine that reaches it.
#[derive(Clone, Copy)]
pub struct Server<'a> {
    pub engine: &'a Engine,
    pub id: &'a str,
}

impl Server<'_> {
    fn exec(self, argv: &[&str], stdin: &[u8]) -> Result<engine::Output> {
        self.engine.exec(self.id, argv, stdin)
    }
}

fn fault(code: &'static str, message: &str) -> Error {
    Error::new(code, message, "")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_end().to_owned()
}

/// Runs one program in the server. A failure keeps the program's own words.
fn run(server: Server, argv: &[&str], stdin: &[u8]) -> Result<Vec<u8>> {
    let output = server.exec(argv, stdin)?;
    if output.exit_code == Some(0) {
        return Ok(output.stdout);
    }
    let mut detail = text(&output.stderr);
    if detail.is_empty() {
        detail = text(&output.stdout);
    }
    let code = match output.exit_code {
        Some(126 | 127) => "not_installed",
        _ => "command_failed",
    };
    let message = match output.exit_code {
        Some(code) => format!("{} failed (exit code {code}).", argv[0]),
        None => format!("{} was cut off.", argv[0]),
    };
    Err(Error::new(code, message, detail))
}

/// Names, ids and image references. A leading dash would be read as an option.
fn argument(value: &str) -> Result<&str> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-/:@+".contains(&byte);
    if !value.is_empty()
        && value.len() <= 255
        && !value.starts_with('-')
        && value.bytes().all(plain)
    {
        Ok(value)
    } else {
        Err(fault(
            "bad_name",
            "Use letters, numbers, dots, dashes, colons and slashes.",
        ))
    }
}

/* Containers */

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Docker,
    Podman,
}

impl Runtime {
    fn program(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Container {
    id: String,
    name: String,
    image: String,
    state: String,
    status: String,
    ports: String,
}

#[derive(Debug, Serialize)]
pub struct ContainerImage {
    id: String,
    name: String,
    size: String,
    created: String,
}

/// Both programs accept the same tab separated template, so one reader serves both.
fn rows<const N: usize>(output: &[u8]) -> Vec<[String; N]> {
    text(output)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::to_owned);
            let row = std::array::from_fn(|_| fields.next().unwrap_or_default());
            (!row.iter().all(String::is_empty)).then_some(row)
        })
        .collect()
}

pub fn containers(server: Server, runtime: Runtime) -> Result<Vec<Container>> {
    let format = "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Ports}}";
    let output = run(
        server,
        &[runtime.program(), "ps", "--all", "--format", format],
        b"",
    )?;
    Ok(rows(&output)
        .into_iter()
        .map(|[id, name, image, state, status, ports]| Container {
            id,
            name,
            image,
            state,
            status,
            ports,
        })
        .collect())
}

pub fn container_images(server: Server, runtime: Runtime) -> Result<Vec<ContainerImage>> {
    let format = "{{.ID}}\t{{.Repository}}:{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}";
    let output = run(
        server,
        &[runtime.program(), "images", "--format", format],
        b"",
    )?;
    Ok(rows(&output)
        .into_iter()
        .map(|[id, name, size, created]| ContainerImage {
            id,
            name,
            size,
            created,
        })
        .collect())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    Remove,
    RemoveImage,
}

pub fn container_action(
    server: Server,
    runtime: Runtime,
    name: &str,
    action: ContainerAction,
) -> Result<()> {
    let verb: &[&str] = match action {
        ContainerAction::Start => &["start"],
        ContainerAction::Stop => &["stop"],
        ContainerAction::Restart => &["restart"],
        ContainerAction::Remove => &["rm", "--force"],
        ContainerAction::RemoveImage => &["rmi"],
    };
    let argv = [&[runtime.program()], verb, &[argument(name)?]].concat();
    run(server, &argv, b"").map(drop)
}

pub fn container_logs(server: Server, runtime: Runtime, name: &str) -> Result<String> {
    let argv = [
        runtime.program(),
        "logs",
        "--timestamps",
        "--tail",
        "500",
        argument(name)?,
    ];
    // Programs in a container write to both streams, and both matter here.
    let output = server.exec(&argv, b"")?;
    if output.exit_code != Some(0) {
        let detail = text(&output.stderr);
        return Err(Error::new(
            "command_failed",
            "The logs could not be read.",
            detail,
        ));
    }
    Ok(in_order(&text(&output.stdout), &text(&output.stderr)))
}

/// The two streams arrive one after the other. The time in front of each line puts them
/// back in the order they were written, and is then left out.
fn in_order(output: &str, errors: &str) -> String {
    let mut lines: Vec<_> = output
        .lines()
        .chain(errors.lines())
        .map(|line| line.split_once(' ').unwrap_or((line, "")))
        .collect();
    lines.sort_by_key(|(time, _)| *time);
    let lines: Vec<_> = lines.into_iter().map(|(_, line)| line).collect();
    lines.join("\n")
}

#[derive(Deserialize)]
pub struct NewContainer {
    image: String,
    name: String,
    /// Server port, container port, and whether it carries TCP or UDP.
    ports: Vec<(u16, u16, Protocol)>,
    env: Vec<String>,
    volumes: Vec<String>,
    command: Vec<String>,
    restart: bool,
}

impl NewContainer {
    fn argv(&self, runtime: Runtime) -> Result<Vec<String>> {
        let mut argv = vec![
            runtime.program().to_owned(),
            "run".into(),
            "--detach".into(),
        ];
        if !self.name.is_empty() {
            argv.extend(["--name".into(), argument(&self.name)?.into()]);
        }
        if self.restart {
            argv.extend(["--restart".into(), "unless-stopped".into()]);
        }
        for (server, container, protocol) in &self.ports {
            let protocol = protocol.name();
            argv.extend([
                "--publish".into(),
                format!("{server}:{container}/{protocol}"),
            ]);
        }
        for pair in &self.env {
            if !pair.split_once('=').is_some_and(|(key, _)| !key.is_empty()) {
                return Err(fault("bad_env", "Write each variable as NAME=value."));
            }
            argv.push(format!("--env={pair}"));
        }
        for volume in &self.volumes {
            if !volume.contains(':') {
                return Err(fault("bad_volume", "Write each volume as name:/path."));
            }
            argv.push(format!("--volume={volume}"));
        }
        argv.push(argument(&self.image)?.into());
        argv.extend(self.command.iter().cloned());
        Ok(argv)
    }
}

pub fn run_container(server: Server, runtime: Runtime, new: &NewContainer) -> Result<()> {
    let argv = new.argv(runtime)?;
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    run(server, &argv, b"").map(drop)
}

/* Kubernetes */

const KUBECTL: [&str; 2] = ["k3s", "kubectl"];

fn kubectl(server: Server, arguments: &[&str], stdin: &[u8]) -> Result<Vec<u8>> {
    run(server, &[&KUBECTL, arguments].concat(), stdin)
}

#[derive(Debug, Default, Serialize)]
pub struct Cluster {
    nodes: Vec<Node>,
    workloads: Vec<Workload>,
    pods: Vec<Pod>,
    services: Vec<Service>,
}

#[derive(Debug, Serialize)]
struct Node {
    name: String,
    ready: bool,
    version: String,
    roles: String,
}

#[derive(Debug, Serialize)]
struct Workload {
    kind: String,
    namespace: String,
    name: String,
    ready: u64,
    wanted: u64,
}

#[derive(Debug, Serialize)]
struct Pod {
    namespace: String,
    name: String,
    phase: String,
    ready: usize,
    containers: usize,
    restarts: u64,
    node: String,
}

#[derive(Debug, Serialize)]
struct Service {
    namespace: String,
    name: String,
    kind: String,
    address: String,
    ports: String,
}

fn string(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

impl Cluster {
    fn read(answer: &[u8]) -> Result<Self> {
        let answer: Value = serde_json::from_slice(answer).map_err(|error| {
            Error::new("bad_answer", "kubectl gave an answer we can't read.", error)
        })?;
        let mut cluster = Self::default();
        for item in list(&answer["items"]) {
            let (meta, spec, status) = (&item["metadata"], &item["spec"], &item["status"]);
            let (name, namespace) = (string(&meta["name"]), string(&meta["namespace"]));
            match item["kind"].as_str().unwrap_or_default() {
                "Node" => cluster.nodes.push(Node {
                    name,
                    ready: list(&status["conditions"])
                        .iter()
                        .any(|c| c["type"] == "Ready" && c["status"] == "True"),
                    version: string(&status["nodeInfo"]["kubeletVersion"]),
                    roles: meta["labels"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(key, _)| key.strip_prefix("node-role.kubernetes.io/"))
                        .collect::<Vec<_>>()
                        .join(", "),
                }),
                "Pod" => {
                    let states = list(&status["containerStatuses"]);
                    // The waiting reason, such as ImagePullBackOff, says more than "Pending".
                    let waiting = states
                        .iter()
                        .find_map(|s| s["state"]["waiting"]["reason"].as_str());
                    let phase = if meta["deletionTimestamp"].is_string() {
                        "Terminating"
                    } else {
                        waiting
                            .or(status["reason"].as_str())
                            .or(status["phase"].as_str())
                            .unwrap_or("Unknown")
                    };
                    cluster.pods.push(Pod {
                        namespace,
                        name,
                        phase: phase.into(),
                        ready: states.iter().filter(|s| s["ready"] == true).count(),
                        containers: list(&spec["containers"]).len(),
                        restarts: states
                            .iter()
                            .filter_map(|s| s["restartCount"].as_u64())
                            .sum(),
                        node: string(&spec["nodeName"]),
                    });
                }
                "Service" => cluster.services.push(Service {
                    namespace,
                    name,
                    kind: string(&spec["type"]),
                    address: string(&spec["clusterIP"]),
                    ports: list(&spec["ports"])
                        .iter()
                        .map(|port| match port["nodePort"].as_u64() {
                            Some(node) => format!("{}:{node}", port["port"]),
                            None => port["port"].to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                }),
                kind @ ("Deployment" | "StatefulSet") => cluster.workloads.push(Workload {
                    kind: kind.to_lowercase(),
                    namespace,
                    name,
                    ready: status["readyReplicas"].as_u64().unwrap_or(0),
                    wanted: spec["replicas"].as_u64().unwrap_or(1),
                }),
                _ => {}
            }
        }
        Ok(cluster)
    }
}

pub fn cluster(server: Server) -> Result<Cluster> {
    let kinds = "nodes,deployments,statefulsets,pods,services";
    let answer = kubectl(
        server,
        &["get", kinds, "--all-namespaces", "--output=json"],
        b"",
    )?;
    Cluster::read(&answer)
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum KubeAction {
    Scale { replicas: u16 },
    Restart,
    Delete,
}

const KINDS: [&str; 4] = ["deployment", "statefulset", "pod", "service"];

pub fn kube_action(
    server: Server,
    kind: &str,
    namespace: &str,
    name: &str,
    action: &KubeAction,
) -> Result<()> {
    if !KINDS.contains(&kind) {
        return Err(fault("bad_name", "That kind can't be changed here."));
    }
    let target = format!("{kind}/{}", argument(name)?);
    let namespace = format!("--namespace={}", argument(namespace)?);
    let argv = match action {
        KubeAction::Scale { replicas } => {
            vec!["scale".into(), target, format!("--replicas={replicas}")]
        }
        KubeAction::Restart => vec!["rollout".into(), "restart".into(), target],
        KubeAction::Delete => vec!["delete".into(), target, "--wait=false".into()],
    };
    let mut argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    argv.push(&namespace);
    kubectl(server, &argv, b"").map(drop)
}

pub fn pod_logs(server: Server, namespace: &str, name: &str) -> Result<String> {
    let namespace = format!("--namespace={}", argument(namespace)?);
    let argv = [
        "logs",
        argument(name)?,
        &namespace,
        "--all-containers",
        "--tail=500",
    ];
    kubectl(server, &argv, b"").map(|output| text(&output))
}

/// Returns kubectl's own summary, such as "deployment.apps/web created".
pub fn kube_apply(server: Server, manifest: &str) -> Result<String> {
    kubectl(server, &["apply", "--filename=-"], manifest.as_bytes()).map(|output| text(&output))
}

/* Files */

#[derive(Debug, Serialize)]
pub struct Entry {
    name: String,
    folder: bool,
    link: bool,
    size: u64,
    modified: u64,
    mode: String,
    owner: String,
}

#[derive(Debug, Serialize)]
pub struct Listing {
    path: String,
    entries: Vec<Entry>,
}

/// Absolute paths only, so a path can never be taken for an option.
fn absolute(path: &str) -> Result<&str> {
    if path.starts_with('/') && path.len() <= 4096 && !path.contains('\0') {
        Ok(path)
    } else {
        Err(fault("bad_path", "That path can't be used."))
    }
}

fn inside(parent: &str, name: &str) -> Result<String> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0', '\n']) {
        return Err(fault("bad_name", "That name can't be used."));
    }
    Ok(format!(
        "{}/{name}",
        absolute(parent)?.trim_end_matches('/')
    ))
}

pub fn list_files(server: Server, path: Option<&str>) -> Result<Listing> {
    let path = match path {
        Some(path) => absolute(path)?.to_owned(),
        None => text(&run(server, &["printenv", "HOME"], b"")?),
    };
    // NUL ends each record because Linux names may hold any other character.
    let format = "%y\\t%Y\\t%s\\t%T@\\t%M\\t%u\\t%f\\0";
    let output = run(
        server,
        &[
            "find",
            "-H",
            &path,
            "-mindepth",
            "1",
            "-maxdepth",
            "1",
            "-printf",
            format,
        ],
        b"",
    )?;
    let mut entries: Vec<Entry> = String::from_utf8_lossy(&output)
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.splitn(7, '\t');
            let mut next = || fields.next();
            let (own, target) = (next()?, next()?);
            Some(Entry {
                folder: target == "d",
                link: own == "l",
                size: next()?.parse().ok()?,
                modified: next()?.split('.').next()?.parse().ok()?,
                mode: next()?.to_owned(),
                owner: next()?.to_owned(),
                name: next()?.to_owned(),
            })
        })
        .collect();
    entries.sort_by(|a, b| (!a.folder, &a.name).cmp(&(!b.folder, &b.name)));
    Ok(Listing { path, entries })
}

pub fn read_file(server: Server, path: &str) -> Result<String> {
    let limit = format!("--bytes={}", TEXT_LIMIT + 1);
    let bytes = run(server, &["head", &limit, absolute(path)?], b"")?;
    if bytes.len() > TEXT_LIMIT {
        return Err(fault(
            "too_big",
            "Files over 1 MB open in the terminal only.",
        ));
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| fault("not_text", "That file isn't text."))
}

/// `before` is the text the editor opened, so someone else's change is never overwritten.
pub fn save_file(server: Server, path: &str, before: &str, after: &str) -> Result<()> {
    if read_file(server, path)? != before {
        return Err(fault("changed", "The file changed since you opened it."));
    }
    run(
        server,
        &["dd", "status=none", &format!("of={}", absolute(path)?)],
        after.as_bytes(),
    )
    .map(drop)
}

pub fn create_entry(server: Server, parent: &str, name: &str, folder: bool) -> Result<()> {
    let path = inside(parent, name)?;
    if folder {
        return run(server, &["mkdir", &path], b"").map(drop);
    }
    // "excl" refuses to touch a file that is already there.
    let target = format!("of={path}");
    run(server, &["dd", "status=none", "conv=excl", &target], b"").map(drop)
}

fn removable(path: &str) -> Result<&str> {
    let path = absolute(path)?;
    if path.split('/').filter(|part| !part.is_empty()).count() < 2 || path.contains("/..") {
        return Err(fault("bad_path", "System folders can't be deleted here."));
    }
    Ok(path)
}

pub fn remove_entry(server: Server, path: &str) -> Result<()> {
    let path = removable(path)?;
    run(
        server,
        &["rm", "--recursive", "--force", "--one-file-system", path],
        b"",
    )
    .map(drop)
}

/// Sends exactly the reviewed bytes as one tar stream.
pub fn import(server: Server, parent: &str, name: &str, review: &Review) -> Result<String> {
    let folder = inside(parent, name)?;
    let broken =
        |error: std::io::Error| Error::new("pack", "The project could not be packed.", error);
    let mut archive = tar::Builder::new(Vec::new());
    // Browsers keep a page longer the older its file is, so a missing date would hide later changes.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    for (path, size) in review.manifest() {
        let mut header = tar::Header::new_gnu();
        header.set_size(size as u64);
        header.set_mode(0o644);
        header.set_mtime(now);
        let contents = review.contents(path).unwrap_or_default();
        archive
            .append_data(&mut header, path, contents)
            .map_err(broken)?;
    }
    let archive = archive.into_inner().map_err(broken)?;
    run(server, &["mkdir", &folder], b"")?;
    let argv = [
        "tar",
        "--extract",
        "--no-same-owner",
        "--directory",
        &folder,
    ];
    run(server, &argv, &archive)?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_cannot_be_smuggled_in_as_names() {
        for bad in ["", "-v", "--privileged", "a b", "a;b", "$(id)", "a\nb"] {
            assert!(argument(bad).is_err(), "{bad:?}");
        }
        for good in ["nginx", "ghcr.io/acme/app:1.2", "web@sha256:ab12"] {
            assert!(argument(good).is_ok(), "{good}");
        }
        for bad in ["", ".", "..", "a/b"] {
            assert!(inside("/home/me", bad).is_err(), "{bad:?}");
        }
        assert!(absolute("--help").is_err());
        for bad in ["/", "/etc", "/etc/", "//etc", "/home/../etc", "tmp/x"] {
            assert!(removable(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn container_choices_become_separate_arguments() {
        let new = NewContainer {
            image: "nginx:alpine".into(),
            name: "web".into(),
            ports: vec![(8080, 80, Protocol::Tcp), (30000, 30000, Protocol::Udp)],
            env: vec!["GREETING=hello; rm -rf /".into()],
            volumes: vec!["data:/data".into()],
            command: vec!["nginx".into(), "-t".into()],
            restart: true,
        };
        let expected = [
            "docker",
            "run",
            "--detach",
            "--name",
            "web",
            "--restart",
            "unless-stopped",
            "--publish",
            "8080:80/tcp",
            "--publish",
            "30000:30000/udp",
            "--env=GREETING=hello; rm -rf /",
            "--volume=data:/data",
            "nginx:alpine",
            "nginx",
            "-t",
        ];
        assert_eq!(new.argv(Runtime::Docker).unwrap(), expected);
    }

    #[test]
    fn logs_of_both_streams_are_in_order() {
        let output = "2026-12-22T20:00:01.000000001Z first\n2026-12-22T20:00:03.000000001Z third";
        let errors = "2026-12-22T20:00:02.000000001Z second one\n2026-12-22T20:00:04.000000001Z ";
        assert_eq!(in_order(output, errors), "first\nsecond one\nthird\n");
    }

    #[test]
    fn a_failing_pod_shows_its_reason() {
        let answer = br#"{"items":[
            {"kind":"Node","metadata":{"name":"n1","labels":{"node-role.kubernetes.io/master":"true"}},
             "status":{"conditions":[{"type":"Ready","status":"True"}],"nodeInfo":{"kubeletVersion":"v1.33.1"}}},
            {"kind":"Pod","metadata":{"name":"web-1","namespace":"default"},"spec":{"containers":[{}],"nodeName":"n1"},
             "status":{"phase":"Pending","containerStatuses":[{"ready":false,"restartCount":3,
              "state":{"waiting":{"reason":"ImagePullBackOff"}}}]}},
            {"kind":"Deployment","metadata":{"name":"web","namespace":"default"},"spec":{"replicas":2},"status":{}}]}"#;
        let cluster = Cluster::read(answer).unwrap();
        assert!(cluster.nodes[0].ready && cluster.nodes[0].roles == "master");
        assert_eq!(cluster.pods[0].phase, "ImagePullBackOff");
        assert_eq!((cluster.pods[0].ready, cluster.pods[0].restarts), (0, 3));
        assert_eq!(
            (cluster.workloads[0].ready, cluster.workloads[0].wanted),
            (0, 2)
        );
        assert!(Cluster::read(b"not json").is_err());
    }
}
