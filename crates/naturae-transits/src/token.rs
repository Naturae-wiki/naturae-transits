//! Where the API token is kept: the OS keychain by default, a file only when
//! the volunteer names one with `--token-file` (decision D14).
//!
//! Nothing here prints, logs or puts a token in an error message.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

/// Which token: a volunteer computer's or a verifier's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Volunteer,
    Verifier,
}

impl Slot {
    pub fn from_flag(verifier: bool) -> Self {
        if verifier {
            Slot::Verifier
        } else {
            Slot::Volunteer
        }
    }

    fn user(self) -> &'static str {
        match self {
            Slot::Volunteer => "volunteer",
            Slot::Verifier => "verifier",
        }
    }
}

/// Storage for the tokens of this computer.
pub trait TokenStore {
    fn load(&self, slot: Slot) -> Result<Option<String>>;
    fn save(&self, slot: Slot, token: &str) -> Result<()>;
    fn delete(&self, slot: Slot) -> Result<()>;
}

/// The OS keychain (service `wiki.naturae.compute`).
pub struct Keychain;

const SERVICE: &str = "wiki.naturae.compute";

impl Keychain {
    fn entry(slot: Slot) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, slot.user()).map_err(|e| anyhow!("keychain: {e}"))
    }
}

impl TokenStore for Keychain {
    fn load(&self, slot: Slot) -> Result<Option<String>> {
        match Self::entry(slot)?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(anyhow!(
                "could not read the OS keychain ({e}); on a computer without one, \
                 use --token-file <path>"
            )),
        }
    }

    fn save(&self, slot: Slot, token: &str) -> Result<()> {
        Self::entry(slot)?.set_password(token).map_err(|e| {
            anyhow!(
                "could not write the OS keychain ({e}); on a computer without one, \
                 use --token-file <path>"
            )
        })
    }

    fn delete(&self, slot: Slot) -> Result<()> {
        match Self::entry(slot)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(anyhow!("could not delete from the OS keychain: {e}")),
        }
    }
}

/// A token file named on the command line. It holds one token (either slot:
/// use one file per slot). On Unix it is created `0600`, atomically, and
/// refused when group or others can read it or when its last component is a
/// link.
pub struct TokenFile(pub PathBuf);

/// A token is 47 bytes; anything much longer is not a token file.
const MAX_TOKEN_FILE: u64 = 256;

impl TokenFile {
    fn describe(&self) -> String {
        self.0.display().to_string()
    }
}

impl TokenStore for TokenFile {
    fn load(&self, _slot: Slot) -> Result<Option<String>> {
        let (mut file, _len) = match crate::fetch::open_regular(&self.0, MAX_TOKEN_FILE) {
            Ok(opened) => opened,
            Err(e) => {
                // A missing file is "no token"; a link, a FIFO or a big file is an error.
                if std::fs::symlink_metadata(&self.0)
                    .is_err_and(|m| m.kind() == std::io::ErrorKind::NotFound)
                {
                    return Ok(None);
                }
                return Err(e.context("the token file cannot be used"));
            }
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = file
                .metadata()
                .with_context(|| format!("reading {}", self.describe()))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                bail!(
                    "{} can be read by other users (mode {:o}); run `chmod 600` on it, or \
                     link again with a new file",
                    self.describe(),
                    mode & 0o777
                );
            }
        }
        let mut text = String::new();
        (&mut file)
            .take(MAX_TOKEN_FILE)
            .read_to_string(&mut text)
            .with_context(|| format!("reading {}", self.describe()))?;
        let token = text.trim();
        Ok((!token.is_empty()).then(|| token.to_string()))
    }

    fn save(&self, _slot: Slot, token: &str) -> Result<()> {
        let parent = match self.0.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let name = self
            .0
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("{} is not a file path", self.describe()))?;
        if !parent.is_dir() {
            bail!("the folder of {} does not exist", self.describe());
        }
        // A new file next to the target, private from its creation, then
        // renamed over it: the target is replaced whole (a link at the target
        // is replaced, never written through) and a crash leaves either the
        // old file or the new one.
        let temp = parent.join(format!(".{name}.{}.tmp", crate::fetch::part_token()));
        let written = write_private(&temp, token).and_then(|()| {
            std::fs::rename(&temp, &self.0).with_context(|| format!("writing {}", self.describe()))
        });
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written
    }

    fn delete(&self, _slot: Slot) -> Result<()> {
        match std::fs::remove_file(&self.0) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("deleting {}", self.describe())),
        }
    }
}

/// Creates `path` (which must not exist) with mode `0600` and writes `text`.
fn write_private(path: &Path, text: &str) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.sync_all())
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
pub mod fake {
    //! An in-memory store: tests never touch the real keychain.

    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct MemoryStore(pub Mutex<HashMap<&'static str, String>>);

    impl MemoryStore {
        pub fn with(slot: Slot, token: &str) -> Self {
            let store = Self::default();
            store.save(slot, token).unwrap();
            store
        }
    }

    impl TokenStore for MemoryStore {
        fn load(&self, slot: Slot) -> Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(slot.user()).cloned())
        }
        fn save(&self, slot: Slot, token: &str) -> Result<()> {
            self.0
                .lock()
                .unwrap()
                .insert(slot.user(), token.to_string());
            Ok(())
        }
        fn delete(&self, slot: Slot) -> Result<()> {
            self.0.lock().unwrap().remove(slot.user());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-token-{tag}-{}-{}",
            std::process::id(),
            crate::fetch::part_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn token_file_round_trip_and_delete() {
        let dir = temp_dir("round");
        let file = TokenFile(dir.join("token"));
        assert_eq!(file.load(Slot::Volunteer).unwrap(), None);
        file.save(Slot::Volunteer, TOKEN).unwrap();
        assert_eq!(file.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        file.delete(Slot::Volunteer).unwrap();
        file.delete(Slot::Volunteer).unwrap();
        assert_eq!(file.load(Slot::Volunteer).unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn token_file_is_created_private_and_leaves_no_temporary() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("mode");
        let path = dir.join("token");
        TokenFile(path.clone())
            .save(Slot::Volunteer, TOKEN)
            .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // Saving again replaces it, still private.
        TokenFile(path.clone())
            .save(Slot::Volunteer, TOKEN)
            .unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn token_file_refuses_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("wide");
        let path = dir.join("token");
        std::fs::write(&path, format!("{TOKEN}\n")).unwrap();
        for mode in [0o644, 0o640, 0o604, 0o660] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let err = TokenFile(path.clone()).load(Slot::Volunteer).unwrap_err();
            assert!(!format!("{err:#}").contains(TOKEN));
            assert!(format!("{err:#}").contains("chmod 600"), "{err:#}");
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(TokenFile(path).load(Slot::Volunteer).unwrap().is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn token_file_is_not_followed_through_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = temp_dir("link");
        let target = dir.join("target");
        std::fs::write(&target, "precious\n").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("token");
        symlink(&target, &link).unwrap();
        // Reading refuses the link even though the target is private.
        assert!(TokenFile(link.clone()).load(Slot::Volunteer).is_err());
        // Saving replaces the link and never writes through it.
        TokenFile(link.clone())
            .save(Slot::Volunteer, TOKEN)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "precious\n");
        assert!(
            !std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            TokenFile(link).load(Slot::Volunteer).unwrap().as_deref(),
            Some(TOKEN)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn token_file_in_a_missing_folder_is_an_error() {
        let dir = temp_dir("missing");
        let file = TokenFile(dir.join("nope").join("token"));
        assert!(file.save(Slot::Volunteer, TOKEN).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
