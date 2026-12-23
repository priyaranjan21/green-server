//! Boots a real server, writes a file, restarts and reads it back: `milestone <data folder>`.
use engine::{Engine, NewServer, servers::State};
use std::time::{Duration, Instant};

fn wait(engine: &Engine, id: &str, wanted: State) -> f32 {
    let started = Instant::now();
    loop {
        let server = engine
            .servers()
            .into_iter()
            .find(|server| server.id == id)
            .unwrap();
        if let Some(error) = &server.error {
            let console = engine.console(id).unwrap_or_default();
            let tail: String = console
                .chars()
                .rev()
                .take(3000)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            panic!("{error}\nconsole:\n{tail}");
        }
        if server.state == wanted {
            return started.elapsed().as_secs_f32();
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn main() {
    let folder = std::env::args().nth(1).expect("data folder");
    let engine = Engine::open_at(&folder).unwrap();
    println!("backend: {:?}", engine.host().backend);
    let id = engine
        .create(NewServer {
            name: "milestone".into(),
            image: "ubuntu-24.04".into(),
            vcpus: 2,
            memory_mib: 2048,
            disk_gib: 10,
            internet: false,
        })
        .unwrap();
    println!(
        "server {id} created in {:.1}s",
        wait(&engine, &id, State::Stopped)
    );
    engine.start(&id).unwrap();
    println!(
        "first boot to login: {:.1}s",
        wait(&engine, &id, State::Running)
    );
    let show = |argv: &[&str]| {
        println!(
            "$ {}\n{}",
            argv.join(" "),
            String::from_utf8_lossy(&engine.exec(&id, argv, b"").unwrap().stdout).trim()
        )
    };
    show(&["uname", "-a"]);
    show(&["systemd-detect-virt"]);
    show(&["nproc"]);
    show(&["free", "-m"]);
    show(&["lsblk"]);
    let marker = format!("written by run {}", std::process::id());
    let saved = engine
        .exec(&id, &["tee", "/home/ubuntu/marker.txt"], marker.as_bytes())
        .unwrap();
    assert_eq!(saved.exit_code, Some(0));
    // An isolated server must not reach the internet, this computer or its network.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let here = format!("10.0.2.2/{}", listener.local_addr().unwrap().port());
    for target in [here.as_str(), "1.1.1.1/443", "192.168.1.1/80"] {
        let script = format!("timeout 4 bash -c '</dev/tcp/{target}'");
        let result = engine.exec(&id, &["bash", "-c", &script], b"").unwrap();
        println!("isolated, connect to {target}: exit {:?}", result.exit_code);
        assert_ne!(result.exit_code, Some(0), "isolation failed for {target}");
    }
    engine.stop(&id).unwrap();
    println!("stopped in {:.1}s", wait(&engine, &id, State::Stopped));

    // A new engine proves that everything needed is on disk.
    drop(engine);
    let engine = Engine::open_at(&folder).unwrap();
    assert!(
        engine.resize(&id, 1, 1024, 5).is_err(),
        "a disk must not shrink"
    );
    engine.resize(&id, 1, 1024, 12).unwrap();
    engine.start(&id).unwrap();
    println!(
        "second boot to login: {:.1}s",
        wait(&engine, &id, State::Running)
    );
    let read = engine
        .exec(&id, &["cat", "/home/ubuntu/marker.txt"], b"")
        .unwrap();
    assert_eq!(
        read.stdout,
        marker.as_bytes(),
        "the file did not survive the restart"
    );
    println!("the file survived the restart");
    let size = engine
        .exec(
            &id,
            &["bash", "-c", "nproc; free -m | grep Mem; df -h / | tail -1"],
            b"",
        )
        .unwrap();
    println!(
        "after resize to 1 CPU, 1 GiB, 12 GiB:\n{}",
        String::from_utf8_lossy(&size.stdout)
    );
    engine.stop(&id).unwrap();
    wait(&engine, &id, State::Stopped);
    println!("server {id} is stopped and kept");
}
