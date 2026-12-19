#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub path: String,
    pub label: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub supports_mft: bool,
}

#[cfg(windows)]
pub fn list_volumes() -> Vec<VolumeInfo> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
    };

    const DRIVE_UNKNOWN: u32 = 0;
    const DRIVE_NO_ROOT_DIR: u32 = 1;

    let mut volumes = Vec::new();

    unsafe {
        let needed = GetLogicalDriveStringsW(0, std::ptr::null_mut());
        if needed == 0 {
            return volumes;
        }
        let mut buf = vec![0u16; (needed as usize) + 1];
        let written = GetLogicalDriveStringsW(needed, buf.as_mut_ptr()) as usize;
        if written == 0 {
            return volumes;
        }

        let slice = &buf[..written.min(buf.len())];
        for entry in slice.split(|&c| c == 0) {
            if entry.is_empty() {
                continue;
            }
            let mut root_w = Vec::with_capacity(entry.len() + 1);
            root_w.extend_from_slice(entry);
            root_w.push(0);

            let drive_type = GetDriveTypeW(root_w.as_ptr());
            if drive_type == DRIVE_UNKNOWN || drive_type == DRIVE_NO_ROOT_DIR {
                continue;
            }

            let mut total_bytes = 0u64;
            let mut free_bytes = 0u64;
            let mut free_avail = 0u64;
            let space_ok = GetDiskFreeSpaceExW(
                root_w.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut free_bytes,
            );
            if space_ok == 0 {
                // Skip unready media (e.g. empty CD/card reader).
                continue;
            }

            let mut label_buf = [0u16; 261];
            let mut fs_buf = [0u16; 64];
            let vol_ok = GetVolumeInformationW(
                root_w.as_ptr(),
                label_buf.as_mut_ptr(),
                label_buf.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_buf.as_mut_ptr(),
                fs_buf.len() as u32,
            );

            let (label, fs_type) = if vol_ok != 0 {
                (
                    utf16_nul_to_string(&label_buf),
                    utf16_nul_to_string(&fs_buf),
                )
            } else {
                (String::new(), String::new())
            };

            let path = String::from_utf16_lossy(entry);
            let used_bytes = total_bytes.saturating_sub(free_bytes);
            let supports_mft = fs_type.eq_ignore_ascii_case("NTFS");

            volumes.push(VolumeInfo {
                path,
                label,
                fs_type,
                total_bytes,
                free_bytes,
                used_bytes,
                supports_mft,
            });
        }
    }

    volumes
}

#[cfg(windows)]
fn utf16_nul_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(windows)]
pub fn is_elevated() -> bool {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Attempts to relaunch the current executable with Administrator privileges via Windows UAC.
/// Returns `true` if the elevated child process started (caller should exit), or `false` if the
/// user declined UAC or elevation could not be started (caller should continue in standard mode).
/// The new process opens `folder` or, without one, what this process was started with.
#[cfg(windows)]
pub fn try_relaunch_elevated(folder: Option<&std::path::Path>) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };

    let mut params = String::from("--no-elevate");
    let args: Vec<String> = match folder {
        Some(folder) => vec![folder.to_string_lossy().into_owned()],
        None => std::env::args()
            .skip(1)
            .filter(|arg| arg != "--no-elevate")
            .collect(),
    };
    for arg in args {
        params.push(' ');
        params.push_str(&quote_argument(&arg));
    }

    let to_wide = |s: &OsStr| -> Vec<u16> { s.encode_wide().chain(std::iter::once(0)).collect() };

    let verb = to_wide(OsStr::new("runas"));
    let file = to_wide(exe.as_os_str());
    let args = to_wide(OsStr::new(&params));

    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (ret as isize) > 32
}

/// Quotes one command line argument so that the started program reads it back unchanged.
/// Backslashes count as escapes only in front of a quote, such as the closing one of `C:\\`.
#[cfg(windows)]
fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            let escapes = if c == '"' {
                backslashes * 2 + 1
            } else {
                backslashes
            };
            out.extend(std::iter::repeat_n('\\', escapes));
            backslashes = 0;
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

#[cfg(not(windows))]
pub fn list_volumes() -> Vec<VolumeInfo> {
    vec![VolumeInfo {
        path: "/".to_string(),
        label: "Root".to_string(),
        fs_type: String::new(),
        total_bytes: 0,
        free_bytes: 0,
        used_bytes: 0,
        supports_mft: false,
    }]
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(not(windows))]
pub fn try_relaunch_elevated(_folder: Option<&std::path::Path>) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::quote_argument;

    #[test]
    fn arguments_survive_the_command_line() {
        assert_eq!(quote_argument(r"C:\"), r"C:\");
        assert_eq!(quote_argument(r"D:\my files"), r#""D:\my files""#);
        assert_eq!(quote_argument(r"D:\my files\"), r#""D:\my files\\""#);
        assert_eq!(quote_argument(r#"a "b""#), r#""a \"b\"""#);
        assert_eq!(quote_argument(""), r#""""#);
    }
}
