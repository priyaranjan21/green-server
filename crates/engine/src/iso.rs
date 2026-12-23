//! Writes the small read-only disk that hands first-boot settings to cloud-init.
//! ISO 9660 with Joliet names, one folder, a few short files.
const SECTOR: usize = 2048;

fn both16(value: u16) -> Vec<u8> {
    [value.to_le_bytes(), value.to_be_bytes()].concat()
}

fn both32(value: u32) -> Vec<u8> {
    [value.to_le_bytes(), value.to_be_bytes()].concat()
}

fn ucs2(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

fn pad(bytes: &mut Vec<u8>, length: usize, fill: &[u8]) {
    while bytes.len() < length {
        let next = fill[bytes.len() % fill.len()];
        bytes.push(next);
    }
}

fn record(name: &[u8], sector: u32, size: u32, folder: bool) -> Vec<u8> {
    let length = (33 + name.len()).next_multiple_of(2);
    let mut bytes = vec![length as u8, 0];
    bytes.extend(both32(sector));
    bytes.extend(both32(size));
    // 1 January 2026, UTC. The value has no effect.
    bytes.extend([126, 1, 1, 0, 0, 0, 0, if folder { 2 } else { 0 }, 0, 0]);
    bytes.extend(both16(1));
    bytes.push(name.len() as u8);
    bytes.extend(name);
    pad(&mut bytes, length, &[0]);
    bytes
}

fn folder(sector: u32, files: &[(Vec<u8>, u32, u32)]) -> Vec<u8> {
    let mut bytes = record(&[0], sector, SECTOR as u32, true);
    bytes.extend(record(&[1], sector, SECTOR as u32, true));
    for (name, start, size) in files {
        bytes.extend(record(name, *start, *size, false));
    }
    assert!(bytes.len() <= SECTOR, "too many files for one sector");
    pad(&mut bytes, SECTOR, &[0]);
    bytes
}

fn descriptor(kind: u8, label: &str, total: u32, tables: [u32; 2], root: u32) -> Vec<u8> {
    let joliet = kind == 2;
    let blank: &[u8] = if joliet { &[0, b' '] } else { b" " };
    let mut bytes = vec![kind];
    bytes.extend(b"CD001\x01\x00");
    pad(&mut bytes, 40, blank);
    bytes.extend(if joliet { ucs2(label) } else { label.into() });
    pad(&mut bytes, 72, blank);
    pad(&mut bytes, 80, &[0]);
    bytes.extend(both32(total));
    if joliet {
        bytes.extend(b"%/E");
    }
    pad(&mut bytes, 120, &[0]);
    bytes.extend(both16(1));
    bytes.extend(both16(1));
    bytes.extend(both16(SECTOR as u16));
    bytes.extend(both32(10));
    bytes.extend(tables[0].to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(tables[1].to_be_bytes());
    bytes.extend([0; 4]);
    bytes.extend(record(&[0], root, SECTOR as u32, true));
    pad(&mut bytes, 813, blank);
    for _ in 0..4 {
        bytes.extend([b'0'; 16]);
        bytes.push(0);
    }
    bytes.push(1);
    pad(&mut bytes, SECTOR, &[0]);
    bytes
}

fn table(root: u32, big: bool) -> Vec<u8> {
    let mut bytes = vec![1, 0];
    bytes.extend(if big {
        root.to_be_bytes()
    } else {
        root.to_le_bytes()
    });
    bytes.extend(if big {
        1u16.to_be_bytes()
    } else {
        1u16.to_le_bytes()
    });
    bytes.extend([0, 0]);
    pad(&mut bytes, SECTOR, &[0]);
    bytes
}

/// Sectors: 16 to 18 descriptors, 19 to 22 path tables, 23 and 24 folders, then files.
pub fn image(label: &str, files: &[(&str, &str)]) -> Vec<u8> {
    const ROOTS: [u32; 2] = [23, 24];
    let mut next = 25u32;
    let mut placed = Vec::new();
    for (name, text) in files {
        placed.push((*name, next, text.len() as u32));
        next += text.len().div_ceil(SECTOR).max(1) as u32;
    }
    let plain = placed
        .iter()
        .enumerate()
        .map(|(index, (_, start, size))| (format!("FILE{index}.;1").into_bytes(), *start, *size))
        .collect::<Vec<_>>();
    let long = placed
        .iter()
        .map(|(name, start, size)| (ucs2(name), *start, *size))
        .collect::<Vec<_>>();
    let mut bytes = vec![0; 16 * SECTOR];
    bytes.extend(descriptor(1, label, next, [19, 20], ROOTS[0]));
    bytes.extend(descriptor(2, label, next, [21, 22], ROOTS[1]));
    let mut end = b"\xffCD001\x01".to_vec();
    pad(&mut end, SECTOR, &[0]);
    bytes.extend(end);
    for root in ROOTS {
        bytes.extend(table(root, false));
        bytes.extend(table(root, true));
    }
    bytes.extend(folder(ROOTS[0], &plain));
    bytes.extend(folder(ROOTS[1], &long));
    for (_, text) in files {
        let mut content = text.as_bytes().to_vec();
        let length = content.len().next_multiple_of(SECTOR).max(SECTOR);
        pad(&mut content, length, &[0]);
        bytes.extend(content);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_sit_where_the_folder_says() {
        let bytes = image(
            "cidata",
            &[("meta-data", "one"), ("user-data", &"x".repeat(3000))],
        );
        assert_eq!(bytes.len() % SECTOR, 0);
        assert_eq!(&bytes[16 * SECTOR..][..7], b"\x01CD001\x01");
        assert_eq!(&bytes[17 * SECTOR + 88..][..3], b"%/E");
        assert_eq!(&bytes[25 * SECTOR..][..3], b"one");
        assert_eq!(bytes[26 * SECTOR], b'x');
        assert_eq!(bytes.len(), 28 * SECTOR);
    }
}
