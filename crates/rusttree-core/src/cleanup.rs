use std::collections::HashSet;

use crate::{DiskTree, NodeId, is_protected};

/// Why a folder is offered for cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanupKind {
    /// Temporary files of Windows and programs.
    Temporary,
    /// Installers Windows Update has downloaded.
    WindowsUpdate,
    BrowserCache,
    /// Shader and other caches that programs rebuild.
    AppCache,
    /// Memory dumps and reports of crashed programs.
    CrashReport,
    /// Downloads that package managers keep for later.
    PackageCache,
    /// `node_modules`, restored by the package manager.
    Dependencies,
    /// Compiler output, restored by building again.
    BuildOutput,
}

#[derive(Debug, Clone, Copy)]
pub struct CleanupItem {
    pub node: NodeId,
    pub kind: CleanupKind,
}

/// Places inside a user's profile, relative to it.
const PROFILE_PLACES: [(&str, CleanupKind); 18] = [
    (r"appdata\local\temp", CleanupKind::Temporary),
    (r"appdata\local\crashdumps", CleanupKind::CrashReport),
    (r"appdata\local\d3dscache", CleanupKind::AppCache),
    (r"appdata\local\nvidia\dxcache", CleanupKind::AppCache),
    (r"appdata\local\nvidia\glcache", CleanupKind::AppCache),
    (r"appdata\local\amd\dxcache", CleanupKind::AppCache),
    (r"appdata\local\amd\dxccache", CleanupKind::AppCache),
    (
        r"appdata\local\microsoft\windows\inetcache",
        CleanupKind::BrowserCache,
    ),
    (r"appdata\local\npm-cache", CleanupKind::PackageCache),
    (r"appdata\local\pip\cache", CleanupKind::PackageCache),
    (r"appdata\local\uv\cache", CleanupKind::PackageCache),
    (r"appdata\local\yarn\cache", CleanupKind::PackageCache),
    (r"appdata\local\go-build", CleanupKind::BuildOutput),
    (r".bun\install\cache", CleanupKind::PackageCache),
    (r".cargo\registry\cache", CleanupKind::PackageCache),
    (r".cargo\registry\src", CleanupKind::PackageCache),
    (r".gradle\caches", CleanupKind::PackageCache),
    (r".nuget\packages", CleanupKind::PackageCache),
];

/// Places under a drive, relative to it.
const DRIVE_PLACES: [(&str, CleanupKind); 4] = [
    (r"windows\temp", CleanupKind::Temporary),
    (
        r"windows\softwaredistribution\download",
        CleanupKind::WindowsUpdate,
    ),
    (
        r"programdata\microsoft\windows\wer\reportqueue",
        CleanupKind::CrashReport,
    ),
    (
        r"programdata\microsoft\windows\wer\reportarchive",
        CleanupKind::CrashReport,
    ),
];

/// Where Chromium-based browsers keep their profiles.
const CHROMIUM_BROWSERS: [&str; 5] = [
    r"appdata\local\google\chrome\user data\",
    r"appdata\local\microsoft\edge\user data\",
    r"appdata\local\bravesoftware\brave-browser\user data\",
    r"appdata\local\vivaldi\user data\",
    r"appdata\local\chromium\user data\",
];
const FIREFOX_PROFILES: &str = r"appdata\local\mozilla\firefox\profiles\";

/// Finds folders whose contents can be downloaded or built again, largest first. Only names and
/// places are looked at; nothing on disk is read or changed. Items never overlap.
pub fn find_cleanup(tree: &DiskTree) -> Vec<CleanupItem> {
    let mut found = Vec::new();
    if tree.node_count() == 0 {
        return found;
    }
    let root = tree.full_path(tree.root).to_lowercase();
    let mut stack = vec![(tree.root, root)];
    while let Some((id, path)) = stack.pop() {
        if let Some(kind) = classify(tree, id, &path) {
            // Everything in it is already covered.
            if tree.node(id).allocated_size > 0 {
                found.push(CleanupItem { node: id, kind });
            }
            continue;
        }
        for child in tree.children(id) {
            if tree.node(child).is_dir {
                let separator = if path.ends_with('\\') { "" } else { "\\" };
                let name = tree.name(child).to_lowercase();
                stack.push((child, format!("{path}{separator}{name}")));
            }
        }
    }
    found.sort_by_key(|item| std::cmp::Reverse(tree.node(item.node).allocated_size));
    found
}

fn classify(tree: &DiskTree, id: NodeId, path: &str) -> Option<CleanupKind> {
    let (_, in_drive) = path.split_once(":\\")?;
    if let Some(kind) = known_place(&DRIVE_PLACES, in_drive) {
        return Some(kind);
    }
    if let Some(in_profile) = in_drive
        .strip_prefix(r"users\")
        .and_then(|rest| rest.split_once('\\'))
        .map(|(_, in_profile)| in_profile)
    {
        if let Some(kind) = known_place(&PROFILE_PLACES, in_profile) {
            return Some(kind);
        }
        if is_browser_cache(in_profile) {
            return Some(CleanupKind::BrowserCache);
        }
    }
    // Programs ship folders with these names too; those are part of the program.
    if is_program_folder(in_drive) {
        return None;
    }
    match path.rsplit('\\').next()? {
        "node_modules" if has_sibling(tree, id, "package.json") => Some(CleanupKind::Dependencies),
        "target" if has_sibling(tree, id, "cargo.toml") => Some(CleanupKind::BuildOutput),
        ".next" | ".nuxt" if has_sibling(tree, id, "package.json") => {
            Some(CleanupKind::BuildOutput)
        }
        "__pycache__" => Some(CleanupKind::BuildOutput),
        _ => None,
    }
}

fn known_place(places: &[(&str, CleanupKind)], path: &str) -> Option<CleanupKind> {
    places
        .iter()
        .find(|(place, _)| *place == path)
        .map(|&(_, kind)| kind)
}

fn is_browser_cache(in_profile: &str) -> bool {
    let chromium = CHROMIUM_BROWSERS
        .iter()
        .find_map(|browser| in_profile.strip_prefix(browser));
    if let Some(rest) = chromium {
        // `<profile>\Cache`; `<profile>\Cache\Cache_Data` is already inside it.
        return rest
            .split_once('\\')
            .is_some_and(|(_, folder)| matches!(folder, "cache" | "code cache" | "gpucache"));
    }
    in_profile
        .strip_prefix(FIREFOX_PROFILES)
        .and_then(|rest| rest.split_once('\\'))
        .is_some_and(|(_, folder)| folder == "cache2")
}

fn is_program_folder(in_drive: &str) -> bool {
    let top = in_drive.split('\\').next().unwrap_or_default();
    matches!(
        top,
        "windows" | "program files" | "program files (x86)" | "programdata" | "$recycle.bin"
    ) || in_drive.contains(r"\appdata\")
}

fn has_sibling(tree: &DiskTree, id: NodeId, name: &str) -> bool {
    let parent = tree.node(id).parent;
    tree.children(parent)
        .into_iter()
        .any(|sibling| tree.name(sibling).eq_ignore_ascii_case(name))
}

impl DiskTree {
    /// What to delete to empty `ids`: each item itself, or the contents of a folder that has to
    /// stay, such as the one for temporary files. Items Windows needs and the root are left out.
    pub fn deletable(&self, ids: impl IntoIterator<Item = NodeId>) -> Vec<NodeId> {
        let disposable: HashSet<NodeId> = ids.into_iter().collect();
        self.outermost(disposable)
            .into_iter()
            .flat_map(|id| {
                let path = self.full_path(id);
                if !is_protected(&path) {
                    // Without the scanned folder there would be nothing left to show.
                    if id == self.root {
                        Vec::new()
                    } else {
                        vec![id]
                    }
                } else if is_emptied_in_place(&path) {
                    self.children(id)
                } else {
                    Vec::new()
                }
            })
            .collect()
    }
}

/// Protected folders that are offered for cleanup: they stay, and their contents go.
fn is_emptied_in_place(path: &str) -> bool {
    let path = path.to_lowercase();
    path.split_once(":\\").is_some_and(|(_, in_drive)| {
        let temp = in_drive
            .strip_prefix(r"users\")
            .and_then(|rest| rest.split_once('\\'))
            .is_some_and(|(_, in_profile)| in_profile == r"appdata\local\temp");
        temp || matches!(
            in_drive,
            r"windows\temp" | r"windows\softwaredistribution\download"
        )
    })
}
