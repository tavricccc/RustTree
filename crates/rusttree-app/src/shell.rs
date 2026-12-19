//! What the app asks of Windows Explorer: opening, showing and recycling items.
//!
//! RustTree usually runs as administrator. Programs it starts must not inherit that, so they are
//! started through the desktop, which runs as the user.

use std::path::{Path, PathBuf};

/// Opens a file with its default program, or a folder in Explorer, as the normal user.
pub fn open(path: &str) {
    platform::launch(path.to_string(), String::new(), String::new());
}

/// Opens a terminal in `folder` as the normal user.
pub fn open_terminal(folder: &str) {
    platform::open_terminal(folder);
}

/// Shows the item selected in an Explorer window.
pub fn reveal(path: &str) {
    platform::reveal(path);
}

/// Shows the system's properties window. Call from the UI thread, which keeps it responsive.
pub fn show_properties(path: &str) {
    platform::show_properties(path);
}

/// Moves items to the Recycle Bin, showing the system's progress window when it takes long and
/// asking before anything too large for the bin is deleted for good. Blocks until done; check
/// the paths to see what is gone.
pub fn move_to_recycle_bin(paths: &[PathBuf]) {
    platform::move_to_recycle_bin(paths);
}

/// The folder a terminal opens in: the item itself, or the one it is in.
pub fn folder_of(path: &str, is_dir: bool) -> String {
    if is_dir {
        return path.to_string();
    }
    Path::new(path)
        .parent()
        .map_or_else(|| path.to_string(), |p| p.to_string_lossy().into_owned())
}

#[cfg(windows)]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use windows::Win32::System::Com::{
        CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE,
        FileOperation, IFileOperation, IShellBrowser, IShellDispatch2, IShellFolderViewDual,
        IShellItem, IShellWindows, SHCreateItemFromParsingName, SHOP_FILEPATH, SHObjectProperties,
        SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL,
    };
    use windows::core::{BSTR, HSTRING, Interface, PCWSTR, Result};

    /// COM on the current thread, released when dropped.
    struct Com;

    impl Com {
        fn start() -> Result<Self> {
            // SAFETY: balanced by `CoUninitialize` in `drop`, which a failure skips.
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            }
            Ok(Self)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: only made after `CoInitializeEx` succeeded on this thread.
            unsafe { CoUninitialize() }
        }
    }

    /// Starts `file` through the desktop. Off the UI thread, as Explorer may be slow to answer.
    pub fn launch(file: String, args: String, folder: String) {
        std::thread::spawn(move || {
            // Without a desktop to ask, nothing starts: running it as administrator is worse.
            if let Err(e) = launch_from_desktop(&file, &args, &folder) {
                eprintln!("could not open {file}: {e}");
            }
        });
    }

    fn launch_from_desktop(file: &str, args: &str, folder: &str) -> Result<()> {
        let _com = Com::start()?;
        // SAFETY: plain COM calls on objects created here, on a thread with COM started.
        unsafe {
            let windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let mut hwnd = 0;
            let desktop: IDispatch = windows.FindWindowSW(
                &VARIANT::from(0),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut hwnd,
                SWFO_NEEDDISPATCH,
            )?;
            let browser: IShellBrowser = desktop
                .cast::<IServiceProvider>()?
                .QueryService(&SID_STopLevelBrowser)?;
            let background: IDispatch = browser
                .QueryActiveShellView()?
                .GetItemObject(SVGIO_BACKGROUND)?;
            let shell: IShellDispatch2 = background
                .cast::<IShellFolderViewDual>()?
                .Application()?
                .cast()?;
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            shell.ShellExecute(
                &BSTR::from(file),
                &VARIANT::from(args),
                &VARIANT::from(folder),
                &VARIANT::default(),
                &VARIANT::from(SW_SHOWNORMAL.0),
            )
        }
    }

    pub fn open_terminal(folder: &str) {
        let windows_terminal = std::env::var_os("LOCALAPPDATA")
            .map(|local| Path::new(&local).join(r"Microsoft\WindowsApps\wt.exe"))
            // An app alias cannot be followed, only looked at.
            .filter(|path| path.symlink_metadata().is_ok());
        let (program, args) = match windows_terminal {
            Some(path) => (path.to_string_lossy().into_owned(), "-d ."),
            None => ("powershell.exe".to_string(), ""),
        };
        launch(program, args.to_string(), folder.to_string());
    }

    pub fn reveal(path: &str) {
        // Explorer reads its own quoting, in which the quotes belong around the path alone.
        let _ = Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn();
    }

    pub fn show_properties(path: &str) {
        // SAFETY: the string outlives the call, which copies it.
        unsafe {
            let _ = SHObjectProperties(None, SHOP_FILEPATH, &HSTRING::from(path), PCWSTR::null());
        }
    }

    pub fn move_to_recycle_bin(paths: &[PathBuf]) {
        if let Err(e) = recycle(paths) {
            eprintln!("moving to the Recycle Bin stopped: {e}");
        }
    }

    fn recycle(paths: &[PathBuf]) -> Result<()> {
        let _com = Com::start()?;
        // SAFETY: plain COM calls on objects created here, on a thread with COM started.
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            operation.SetOperationFlags(
                FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI,
            )?;
            let mut queued = false;
            for path in paths {
                // An item that is already gone must not stop the others.
                let item: Result<IShellItem> =
                    SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None);
                if let Ok(item) = item {
                    operation.DeleteItem(&item, None)?;
                    queued = true;
                }
            }
            if queued {
                operation.PerformOperations()?;
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::PathBuf;
    use std::process::Command;

    const OPEN: &str = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };

    pub fn launch(file: String, _args: String, _folder: String) {
        let _ = Command::new(OPEN).arg(file).spawn();
    }

    pub fn open_terminal(folder: &str) {
        let _ = Command::new(OPEN).arg(folder).spawn();
    }

    pub fn reveal(path: &str) {
        let _ = Command::new(OPEN)
            .arg(super::folder_of(path, false))
            .spawn();
    }

    pub fn show_properties(_path: &str) {}

    pub fn move_to_recycle_bin(_paths: &[PathBuf]) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Puts two small items of its own in the real Recycle Bin:
    /// `cargo test -p rusttree-app recycle -- --ignored`
    #[test]
    #[ignore = "uses the real Recycle Bin"]
    fn recycle_takes_files_and_folders_and_skips_missing_ones() {
        let base = std::env::temp_dir().join(format!("rusttree-recycle-{}", std::process::id()));
        let folder = base.join("folder with spaces");
        std::fs::create_dir_all(folder.join("deep")).unwrap();
        std::fs::write(folder.join("deep").join("a.txt"), "a").unwrap();
        let file = base.join("檔案.txt");
        let keep = base.join("keep.txt");
        std::fs::write(&file, "b").unwrap();
        std::fs::write(&keep, "c").unwrap();

        move_to_recycle_bin(&[base.join("missing.txt"), folder.clone(), file.clone()]);

        assert!(!folder.exists() && !file.exists());
        assert!(keep.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Runs a command through the desktop, as files and terminals are opened:
    /// `cargo test -p rusttree-app desktop -- --ignored`
    #[test]
    #[ignore = "needs a signed-in desktop"]
    fn the_desktop_starts_programs_in_the_given_folder() {
        let folder = std::env::temp_dir().join(format!("rusttree open {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        platform::launch(
            "cmd.exe".into(),
            "/c echo ok> done.txt".into(),
            folder.to_string_lossy().into_owned(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !folder.join("done.txt").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(folder.join("done.txt").exists());
        // The program may hold its folder a moment longer; it is only a temporary one.
        let _ = std::fs::remove_dir_all(&folder);
    }
}
