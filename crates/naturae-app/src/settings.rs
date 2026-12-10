//! The app's own settings, `settings.json` in the app's folder (beside the
//! work folder, never inside it: plan, D9). For now it holds one choice,
//! the group of screens the window was last on. Fields this version does
//! not know are kept as they are, so a later version's file survives an
//! older one; a missing or broken file is the defaults.

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value};

use crate::wiki::Group;

const FILE: &str = "settings.json";
const VERSION: u64 = 1;
/// A settings file larger than this is not read.
const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// Reading or computing: what the window was last on. `None` before
    /// the person has chosen once.
    pub last_group: Option<Group>,
    /// Everything else the file held.
    rest: Map<String, Value>,
}

impl Settings {
    /// These settings, with `group` as the one last used.
    pub fn on(mut self, group: Group) -> Self {
        self.last_group = Some(group);
        self
    }
}

/// The settings kept in `dir`, or the defaults.
pub fn load(dir: &Path) -> Settings {
    let path = dir.join(FILE);
    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_BYTES);
    let map = small
        .then(|| std::fs::read(&path).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
        .unwrap_or_default();
    let last_group = map
        .get("last_group")
        .and_then(Value::as_str)
        .and_then(Group::from_key);
    Settings {
        last_group,
        rest: map,
    }
}

/// Writes `settings` to `dir`, which is made if it is not there, for this
/// user only. The file is replaced whole, never left half written.
pub fn save(dir: &Path, settings: &Settings) -> std::io::Result<()> {
    let mut map = settings.rest.clone();
    map.insert("version".into(), VERSION.into());
    match settings.last_group {
        Some(group) => map.insert("last_group".into(), group.key().into()),
        None => map.remove("last_group"),
    };
    let text = serde_json::to_vec_pretty(&Value::Object(map)).map_err(std::io::Error::other)?;
    make_private_dir(dir)?;
    let part = dir.join(format!("{FILE}.part"));
    let mut file = private_file(&part)?;
    file.write_all(&text)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, dir.join(FILE))
}

#[cfg(unix)]
pub(crate) fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if !dir.is_dir() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // The mode asked for is cut by the umask at most; make it exact.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

#[cfg(unix)]
pub(crate) fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
pub(crate) fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::create(path)
}
