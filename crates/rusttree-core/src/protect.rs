/// Folders directly under a drive that Windows or installed programs need.
const DRIVE_FOLDERS: [&str; 12] = [
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "users",
    "recovery",
    "boot",
    "efi",
    "perflogs",
    "system volume information",
    "$recycle.bin",
    "$winreagent",
];

/// Files directly under a drive that Windows keeps in use.
const DRIVE_FILES: [&str; 8] = [
    "pagefile.sys",
    "swapfile.sys",
    "hiberfil.sys",
    "dumpstack.log.tmp",
    "dumpstack.log",
    "bootmgr",
    "bootnxt",
    "bootsect.bak",
];

/// Folders in a user's profile that hold the settings of every program.
const PROFILE_FOLDERS: [&str; 5] = [
    "appdata",
    r"appdata\local",
    r"appdata\locallow",
    r"appdata\roaming",
    r"appdata\local\temp",
];

/// The only places in the Windows folder whose contents can be deleted safely.
const DISPOSABLE_WINDOWS_FOLDERS: [&str; 2] = [r"temp\", r"softwaredistribution\download\"];

/// Whether deleting `path` could break Windows or every installed program, so the app refuses to.
/// Expects an absolute path; anything else is protected too.
pub fn is_protected(path: &str) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    let Some((drive, rest)) = path.split_once(":\\") else {
        // Network shares have no system folders, but the share itself stays.
        let share = path.strip_prefix(r"\\").map(|p| p.trim_end_matches('\\'));
        return share.is_none_or(|p| p.split('\\').count() <= 2);
    };
    let rest = rest.trim_end_matches('\\');
    if drive.len() != 1 || rest.is_empty() {
        return true;
    }

    let (top, inside) = rest.split_once('\\').unwrap_or((rest, ""));
    if inside.is_empty() {
        // NTFS keeps its own files in the root under names such as `$MFT`.
        return top.starts_with('$') || DRIVE_FOLDERS.contains(&top) || DRIVE_FILES.contains(&top);
    }
    match top {
        "windows" => !DISPOSABLE_WINDOWS_FOLDERS
            .iter()
            .any(|folder| inside.starts_with(folder)),
        "system volume information" | "$recycle.bin" | "$extend" | "recovery" | "boot" | "efi" => {
            true
        }
        "users" => match inside.split_once('\\') {
            None => true,
            Some((_, in_profile)) => {
                PROFILE_FOLDERS.contains(&in_profile) || in_profile.starts_with("ntuser.dat")
            }
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_protected;

    #[test]
    fn system_places_are_protected() {
        for path in [
            r"C:\",
            r"C:",
            r"c:\Windows",
            r"C:\Windows\System32\drivers",
            r"C:\Windows\Temp",
            r"C:\Windows\SoftwareDistribution\Download",
            r"C:\Program Files",
            r"C:\Users",
            r"C:\Users\amy",
            r"C:\Users\amy\AppData",
            r"C:\Users\amy\AppData\Local\",
            r"C:\Users\amy\AppData\Local\Temp",
            r"C:\Users\amy\NTUSER.DAT",
            r"D:\$RECYCLE.BIN\S-1-5-21\$RABC.zip",
            r"C:\pagefile.sys",
            r"C:\$MFT",
            r"\\nas\media",
            "relative",
            "",
        ] {
            assert!(is_protected(path), "{path} must be protected");
        }
    }

    #[test]
    fn ordinary_items_can_be_deleted() {
        for path in [
            r"C:\games",
            r"C:\Windows\Temp\setup.log",
            r"C:\Windows\SoftwareDistribution\Download\abc",
            r"C:\Windows.old",
            r"C:\Program Files\Old App",
            r"C:\Users\amy\Downloads\movie.mkv",
            r"C:\Users\amy\AppData\Local\Temp\x.tmp",
            r"D:\project\node_modules",
            r"\\nas\media\film.mkv",
        ] {
            assert!(!is_protected(path), "{path} must be deletable");
        }
    }
}
