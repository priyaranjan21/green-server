//! Resource use, measured by the server's own kernel.
use crate::{Error, Result, pending::Stats, servers::Output};

/// Two CPU samples, then memory, disk and network counters.
pub const SCRIPT: &str = "head -1 /proc/stat; sleep 0.3; head -1 /proc/stat; \
    grep -E '^(MemTotal|MemAvailable):' /proc/meminfo; \
    echo disk $(df -kP / | tail -1); \
    grep -v 'lo:' /proc/net/dev | grep ':' | sed 's/:/ /; s/^/net /'";

pub fn read(output: &Output) -> Result<Stats> {
    if output.exit_code != Some(0) {
        return Err(Error::new(
            "stats",
            "The server did not report its resource use.",
            String::from_utf8_lossy(&output.stderr),
        ));
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

fn parse(text: &str) -> Stats {
    let mut cpu = Vec::new();
    let (mut total, mut available, mut disk) = (None, None, None);
    let mut network: Option<(u64, u64)> = None;
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let number = |index: usize| {
            fields
                .get(index)
                .and_then(|field| field.parse::<u64>().ok())
        };
        match fields.first().copied() {
            Some("cpu") => {
                // user, nice, system, idle, iowait, irq, softirq, steal
                let times: Vec<u64> = (1..=8).filter_map(number).collect();
                if times.len() == 8 {
                    cpu.push((times.iter().sum::<u64>(), times[3] + times[4]));
                }
            }
            Some("MemTotal:") => total = number(1),
            Some("MemAvailable:") => available = number(1),
            Some("disk") => disk = number(3),
            Some("net") => {
                if let (Some(received), Some(sent)) = (number(2), number(10)) {
                    let sum = network.get_or_insert((0, 0));
                    sum.0 += received;
                    sum.1 += sent;
                }
            }
            _ => {}
        }
    }
    let cpu_percent = match cpu[..] {
        [(before, idle_before), (after, idle_after)] if after > before => {
            let idle = idle_after.saturating_sub(idle_before) as f32;
            Some((100.0 * (1.0 - idle / (after - before) as f32)).clamp(0.0, 100.0))
        }
        _ => None,
    };
    Stats {
        cpu_percent,
        memory_used_mib: total
            .zip(available)
            .map(|(total, free)| total.saturating_sub(free) / 1024),
        disk_used_mib: disk.map(|kib| kib / 1024),
        net_rx_bytes: network.map(|sum| sum.0),
        net_tx_bytes: network.map(|sum| sum.1),
    }
}

#[cfg(windows)]
pub fn local_time() -> String {
    // SAFETY: an all-zero SYSTEMTIME is valid, and the call only fills it in.
    let now = unsafe {
        let mut now = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        now
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

/// See `schedule::minutes`.
#[cfg(windows)]
pub fn local_minutes() -> i64 {
    // SAFETY: an all-zero SYSTEMTIME is valid, and the call only fills it in.
    let now = unsafe {
        let mut now = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        now
    };
    crate::schedule::minutes(
        now.wYear.into(),
        now.wMonth.into(),
        now.wDay.into(),
        now.wHour.into(),
        now.wMinute.into(),
    )
}

#[cfg(not(windows))]
pub fn local_minutes() -> i64 {
    0
}

#[cfg(not(windows))]
pub fn local_time() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    #[test]
    fn counters_become_percentages_and_sizes() {
        let stats = super::parse(
            "cpu 100 0 100 700 100 0 0 0 0 0\ncpu 125 0 125 740 110 0 0 0 0 0\n\
             MemTotal: 2048000 kB\nMemAvailable: 1024000 kB\n\
             disk /dev/vda1 10000000 2048000 7000000 20% /\n\
             net ens2 500 1 0 0 0 0 0 0 900 2 0 0 0 0 0 0\n",
        );
        assert_eq!(stats.cpu_percent, Some(50.0));
        assert_eq!(stats.memory_used_mib, Some(1000));
        assert_eq!(stats.disk_used_mib, Some(2000));
        assert_eq!(
            (stats.net_rx_bytes, stats.net_tx_bytes),
            (Some(500), Some(900))
        );
    }

    #[test]
    fn missing_counters_stay_unknown() {
        let stats = super::parse("");
        assert!(
            stats.cpu_percent.is_none()
                && stats.memory_used_mib.is_none()
                && stats.net_rx_bytes.is_none()
        );
    }
}
