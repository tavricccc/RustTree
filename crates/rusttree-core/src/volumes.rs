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
                (utf16_nul_to_string(&label_buf), utf16_nul_to_string(&fs_buf))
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
