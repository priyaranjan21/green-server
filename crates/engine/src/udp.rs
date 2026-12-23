//! Carries UDP to a server. QEMU drops a server's UDP answers when the server is
//! isolated, so packets travel inside the SSH connection instead.
use crate::{Error, Result, backend::Machine, guest, pending::Port};
use std::{
    collections::HashMap,
    io::{BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    process::Child,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const CLIENTS: usize = 1024;

/// Numbers stand for client addresses, because the server cannot see those.
#[derive(Default)]
struct Clients {
    numbers: HashMap<SocketAddr, (u16, Instant)>,
    addresses: HashMap<u16, SocketAddr>,
    next: u16,
}

impl Clients {
    fn number(&mut self, address: SocketAddr) -> u16 {
        if let Some((number, seen)) = self.numbers.get_mut(&address) {
            *seen = Instant::now();
            return *number;
        }
        if self.numbers.len() >= CLIENTS
            && let Some((oldest, number)) = self
                .numbers
                .iter()
                .min_by_key(|(_, (_, seen))| *seen)
                .map(|(a, (n, _))| (*a, *n))
        {
            self.numbers.remove(&oldest);
            self.addresses.remove(&number);
        }
        while self.addresses.contains_key(&self.next) {
            self.next = self.next.wrapping_add(1);
        }
        let number = self.next;
        self.next = self.next.wrapping_add(1);
        self.numbers.insert(address, (number, Instant::now()));
        self.addresses.insert(number, address);
        number
    }
}

fn lock(clients: &Mutex<Clients>) -> MutexGuard<'_, Clients> {
    clients
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn frame(number: u16, data: &[u8]) -> Vec<u8> {
    // A UDP packet is always shorter than 65536 bytes.
    let mut frame = Vec::with_capacity(4 + data.len());
    frame.extend(number.to_be_bytes());
    frame.extend((data.len() as u16).to_be_bytes());
    frame.extend(data);
    frame
}

fn read_frame(source: &mut impl Read) -> std::io::Result<(u16, Vec<u8>)> {
    let mut head = [0; 4];
    source.read_exact(&mut head)?;
    let mut data = vec![0; usize::from(u16::from_be_bytes([head[2], head[3]]))];
    source.read_exact(&mut data)?;
    Ok((u16::from_be_bytes([head[0], head[1]]), data))
}

pub struct Relay {
    process: Child,
    ended: Arc<AtomicBool>,
}

impl Relay {
    pub fn start(machine: &Machine, id: &str, port: Port) -> Result<Self> {
        let failed =
            |error: std::io::Error| Error::new("port", "The UDP port could not be opened.", error);
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port.host_port)).map_err(failed)?;
        socket
            .set_read_timeout(Some(Duration::from_millis(500)))
            .map_err(failed)?;
        let answers = socket.try_clone().map_err(failed)?;
        let guest_port = port.guest_port.to_string();
        let script = include_str!("udp.py");
        let mut process =
            guest::pipe(machine, id, &["python3", "-c", script, &guest_port]).map_err(failed)?;
        let missing = || failed(ErrorKind::BrokenPipe.into());
        let mut to_server = process.stdin.take().ok_or_else(missing)?;
        let mut from_server = BufReader::new(process.stdout.take().ok_or_else(missing)?);
        let ended = Arc::new(AtomicBool::new(false));
        let clients = Arc::new(Mutex::new(Clients::default()));

        let (stop, known) = (ended.clone(), clients.clone());
        std::thread::spawn(move || {
            let mut buffer = vec![0; 65536];
            while !stop.load(Ordering::Relaxed) {
                // Windows reports an earlier unreachable client here. It is no reason to stop.
                let Ok((count, address)) = socket.recv_from(&mut buffer) else {
                    continue;
                };
                let number = lock(&known).number(address);
                let sent = to_server.write_all(&frame(number, &buffer[..count]));
                if sent.and_then(|()| to_server.flush()).is_err() {
                    break;
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        let stop = ended.clone();
        std::thread::spawn(move || {
            while let Ok((number, data)) = read_frame(&mut from_server) {
                let address = lock(&clients).addresses.get(&number).copied();
                if let Some(address) = address {
                    let _ = answers.send_to(&data, address);
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        Ok(Self { process, ended })
    }

    pub fn alive(&self) -> bool {
        !self.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Relaxed);
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_survive_the_trip() {
        let bytes = [frame(7, b"hello"), frame(65535, b"")].concat();
        let mut source = bytes.as_slice();
        assert_eq!(read_frame(&mut source).unwrap(), (7, b"hello".to_vec()));
        assert_eq!(read_frame(&mut source).unwrap(), (65535, Vec::new()));
        assert!(read_frame(&mut source).is_err());
    }

    #[test]
    fn clients_keep_their_number_and_old_ones_make_room() {
        let mut clients = Clients::default();
        let address = |port: u16| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let first = clients.number(address(1));
        assert_eq!(clients.number(address(1)), first);
        assert_ne!(clients.number(address(2)), first);
        for port in 3..3000 {
            clients.number(address(port));
        }
        assert!(
            clients.numbers.len() <= CLIENTS && clients.addresses.len() == clients.numbers.len()
        );
    }
}
