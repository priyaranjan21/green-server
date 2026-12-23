//! Starts a program with fewer Windows rights than the person who runs this app. It
//! can write only where a label allows it, holds no privileges, and cannot start other
//! programs. It can still read what the person can read.
use std::{
    io,
    os::windows::{ffi::OsStrExt, io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Child, Command},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, LocalFree},
    Security::{
        ACL, AdjustTokenPrivileges,
        Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
            SetNamedSecurityInfoW,
        },
        GetSecurityDescriptorSacl, GetTokenInformation, LABEL_SECURITY_INFORMATION,
        LookupPrivilegeValueW, SE_PRIVILEGE_REMOVED, SID, SID_AND_ATTRIBUTES, SetTokenInformation,
        TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_PRIVILEGES, TOKEN_MANDATORY_LABEL, TOKEN_PRIVILEGES,
        TOKEN_QUERY, TokenIntegrityLevel, TokenPrivileges,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
            JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS,
            JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
            JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
            JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
            JobObjectBasicLimitInformation, JobObjectBasicUIRestrictions, SetInformationJobObject,
        },
        Threading::{OpenProcessToken, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
    },
};

const NO_WINDOW: u32 = 0x0800_0000;
const SUSPENDED: u32 = 0x4;
const LOW: u32 = 0x1000;
const LABEL: u32 = 0x20;

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle came from Windows and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn checked(done: i32) -> io::Result<()> {
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Lets programs with few rights write to this file, or to everything in this folder.
pub fn allow(path: &Path) -> io::Result<()> {
    let rule = if path.is_dir() {
        "S:(ML;OICI;NW;;;LW)"
    } else {
        "S:(ML;;NW;;;LW)"
    };
    let (rule, path) = (wide(rule.as_ref()), wide(path.as_os_str()));
    let mut descriptor = ptr::null_mut();
    let (mut present, mut defaulted) = (0, 0);
    let mut list: *mut ACL = ptr::null_mut();
    // SAFETY: both texts end in zero. `list` points into the descriptor, which is freed
    // after its last use.
    unsafe {
        checked(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rule.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        ))?;
        let result = checked(GetSecurityDescriptorSacl(
            descriptor,
            &mut present,
            &mut list,
            &mut defaulted,
        ))
        .and_then(|()| {
            match SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                LABEL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
                list,
            ) {
                0 => Ok(()),
                code => Err(io::Error::from_raw_os_error(code as i32)),
            }
        });
        LocalFree(descriptor.cast());
        result
    }
}

/// Starts the program. If any right cannot be taken away, it never runs.
pub fn spawn(command: &mut Command) -> io::Result<Child> {
    let mut child = command.creation_flags(NO_WINDOW | SUSPENDED).spawn()?;
    let process = child.as_raw_handle() as HANDLE;
    let result = lower(process)
        .and_then(|()| confine(process))
        .and_then(|()| resume(child.id()));
    if let Err(error) = result {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok(child)
}

fn lower(process: HANDLE) -> io::Result<()> {
    let mut token = ptr::null_mut();
    let access = TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_PRIVILEGES;
    // SAFETY: `process` is a live child. Every buffer outlives its call and its real size
    // is passed. The list of privileges is read into memory aligned for it, and Windows
    // keeps its count within that memory.
    unsafe {
        checked(OpenProcessToken(process, access, &mut token))?;
        let token = Owned(token);

        let mut size = 0;
        GetTokenInformation(token.0, TokenPrivileges, ptr::null_mut(), 0, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8).max(2)];
        checked(GetTokenInformation(
            token.0,
            TokenPrivileges,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 8) as u32,
            &mut size,
        ))?;
        // Without this one, opening a file would need rights on every folder above it.
        let mut keep = std::mem::zeroed();
        let name = wide("SeChangeNotifyPrivilege".as_ref());
        checked(LookupPrivilegeValueW(ptr::null(), name.as_ptr(), &mut keep))?;
        let list = buffer.as_mut_ptr().cast::<TOKEN_PRIVILEGES>();
        let count = (*list).PrivilegeCount as usize;
        let first = (&raw mut (*list).Privileges)
            .cast::<windows_sys::Win32::Security::LUID_AND_ATTRIBUTES>();
        for index in 0..count {
            let entry = first.add(index);
            if (*entry).Luid.LowPart != keep.LowPart || (*entry).Luid.HighPart != keep.HighPart {
                (*entry).Attributes = SE_PRIVILEGE_REMOVED;
            }
        }
        checked(AdjustTokenPrivileges(
            token.0,
            0,
            list,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        ))?;
        if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            return Err(io::Error::from_raw_os_error(ERROR_NOT_ALL_ASSIGNED as i32));
        }

        let mut level: SID = std::mem::zeroed();
        level.Revision = 1;
        level.SubAuthorityCount = 1;
        level.IdentifierAuthority.Value = [0, 0, 0, 0, 0, 16];
        level.SubAuthority = [LOW];
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: (&raw mut level).cast(),
                Attributes: LABEL,
            },
        };
        checked(SetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            (&raw const label).cast(),
            (size_of_val(&label) + size_of_val(&level)) as u32,
        ))
    }
}

/// The limits stay for as long as the program runs, also after this app has ended. A
/// server must not lose its power because this app closed.
fn confine(process: HANDLE) -> io::Result<()> {
    // SAFETY: all-zero limits are valid, and the structures' real sizes are passed.
    unsafe {
        let job = CreateJobObjectW(ptr::null(), ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Owned(job);
        let mut limits: JOBOBJECT_BASIC_LIMIT_INFORMATION = std::mem::zeroed();
        limits.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        limits.ActiveProcessLimit = 1;
        checked(SetInformationJobObject(
            job.0,
            JobObjectBasicLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        let screen = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        checked(SetInformationJobObject(
            job.0,
            JobObjectBasicUIRestrictions,
            (&raw const screen).cast(),
            size_of_val(&screen) as u32,
        ))?;
        checked(AssignProcessToJobObject(job.0, process))
    }
}

/// A program that was started suspended has exactly one thread.
fn resume(id: u32) -> io::Result<()> {
    // SAFETY: the entry's size is set before use, and both handles are closed at the end.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if all as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        let all = Owned(all);
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(all.0, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == id {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                if thread.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let thread = Owned(thread);
                if ResumeThread(thread.0) == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                return Ok(());
            }
            more = Thread32Next(all.0, &mut entry);
        }
    }
    Err(io::Error::other("the new program has no thread"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_program_with_few_rights_writes_only_where_it_may() {
        let folder = std::env::temp_dir().join(format!("green-{}", uuid::Uuid::new_v4()));
        let open = folder.join("open");
        fs::create_dir_all(&open).unwrap();
        fs::write(folder.join("disk"), "old").unwrap();
        fs::write(folder.join("key"), "secret").unwrap();
        allow(&open).unwrap();
        allow(&folder.join("disk")).unwrap();
        let run = |line: &str| {
            let mut command = Command::new("cmd.exe");
            command.args(["/d", "/c", line]).current_dir(&folder);
            command.stdout(std::process::Stdio::null());
            command.stderr(std::process::Stdio::null());
            spawn(&mut command).unwrap().wait().unwrap().success()
        };
        assert!(run("echo new> open\\file"));
        assert!(run("echo new> disk"));
        assert!(!run("echo new> file"));
        assert!(!run("echo new> key"));
        run("del /q key");
        assert_eq!(fs::read_to_string(folder.join("key")).unwrap(), "secret");
        assert!(
            fs::read_to_string(folder.join("disk"))
                .unwrap()
                .contains("new")
        );
        // It can read, and it cannot start another program.
        assert!(run("type key"));
        assert!(!run("whoami.exe"));
        fs::remove_dir_all(folder).unwrap();
    }
}
