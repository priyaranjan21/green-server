//! Tries the terminal, ports, resource use and log on an existing server: `features <data folder>`.
use engine::{Engine, servers::State};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::mpsc,
    time::{Duration, Instant},
};

fn wait(engine: &Engine, id: &str, wanted: State) {
    loop {
        let server = engine
            .servers()
            .into_iter()
            .find(|server| server.id == id)
            .unwrap();
        assert!(server.error.is_none(), "{:?}", server.error);
        if server.state == wanted {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn get(port: u16) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(b"GET /page.txt HTTP/1.0\r\n\r\n")?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    Ok(text)
}

fn main() {
    let folder = std::env::args().nth(1).expect("data folder");
    let engine = Engine::open_at(folder).unwrap();
    let id = engine.servers().first().expect("a server").id.clone();
    engine.start(&id).unwrap();
    wait(&engine, &id, State::Running);

    let started = Instant::now();
    println!(
        "{:?} in {:?}",
        engine.stats(&id).unwrap(),
        started.elapsed()
    );

    let web = "mkdir -p ~/site && echo hello-from-the-server > ~/site/page.txt && \
               (setsid python3 -m http.server 8000 -d ~/site >/dev/null 2>&1 < /dev/null &)";
    engine.exec(&id, &["bash", "-c", web], b"").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    engine.publish(&id, 8000, port).unwrap();
    assert!(engine.publish(&id, 8000, port).is_err());
    let page = get(port).unwrap();
    assert!(page.contains("hello-from-the-server"), "{page}");
    println!("a website in the server answered on 127.0.0.1:{port}");
    engine.unpublish(&id, port).unwrap();
    assert!(get(port).is_err(), "the closed port still answers");
    println!("the closed port no longer answers");

    let (send, receive) = mpsc::channel();
    let shell = engine
        .shell_open(
            &id,
            100,
            30,
            Box::new(move |bytes| drop(send.send(bytes.map(<[u8]>::to_vec)))),
        )
        .unwrap();
    // Windows asks the terminal where its cursor is before it shows anything.
    shell.write(b"\x1b[1;1R").unwrap();
    shell.resize(132, 40).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    shell
        .write(b"stty size; echo sum-$((40+2)); exit\r")
        .unwrap();
    let mut screen = Vec::new();
    let ended = loop {
        match receive.recv_timeout(Duration::from_secs(15)) {
            Ok(Some(bytes)) => screen.extend(bytes),
            Ok(None) => break true,
            Err(_) => break false,
        }
    };
    let screen = String::from_utf8_lossy(&screen);
    assert!(
        screen.contains("sum-42") && screen.contains("40 132") && ended,
        "ended {ended}: {screen}"
    );
    println!("the terminal ran commands, followed a resize and reported its end");

    engine.stop(&id).unwrap();
    wait(&engine, &id, State::Stopped);
    for line in engine.log(&id, 0).unwrap() {
        println!("{} {} {} {}", line.seq, line.time, line.source, line.text);
    }
}
