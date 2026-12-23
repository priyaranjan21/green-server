//! Encrypts small secrets for the signed-in Windows user, with Windows' own DPAPI.
//! Other users of this computer, and a copy of the file elsewhere, cannot read them.
use std::{io, ptr};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

fn convert(data: &[u8], seal: bool) -> io::Result<Vec<u8>> {
    let size = u32::try_from(data.len()).map_err(io::Error::other)?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: size,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: both structures outlive the call, and Windows only reads the input.
    // On success it returns a buffer of cbData bytes, which is copied and then freed.
    unsafe {
        let done = if seal {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

pub fn seal(data: &[u8]) -> io::Result<Vec<u8>> {
    convert(data, true)
}

pub fn open(data: &[u8]) -> io::Result<Vec<u8>> {
    convert(data, false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_secret_is_unreadable_until_it_is_opened() {
        let sealed = super::seal(b"account key").unwrap();
        assert!(!sealed.windows(7).any(|part| part == b"account"));
        assert_eq!(super::open(&sealed).unwrap(), b"account key");
        let mut changed = sealed;
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(super::open(&changed).is_err());
    }
}
