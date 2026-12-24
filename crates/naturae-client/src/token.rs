//! Where the API token is kept: the OS keychain by default, a file when the
//! volunteer names one with `--token-file` (decision D14) or when the
//! computer's keychain cannot be used ([`KeychainOrFile`]). A build
//! without the `keychain` feature (no system library needed on Linux) has
//! only token files.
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

    fn other(self) -> Self {
        match self {
            Slot::Volunteer => Slot::Verifier,
            Slot::Verifier => Slot::Volunteer,
        }
    }
}

/// Storage for the tokens of this computer.
pub trait TokenStore {
    fn load(&self, slot: Slot) -> Result<Option<String>>;
    fn save(&self, slot: Slot, token: &str) -> Result<()>;
    fn delete(&self, slot: Slot) -> Result<()>;
}

/// The OS keychain (service `wiki.naturae.compute`; the end-to-end build
/// uses another service, so it can never read the real token).
pub struct Keychain;

#[cfg_attr(any(not(feature = "keychain"), feature = "e2e"), allow(dead_code))]
const PRODUCTION_SERVICE: &str = "wiki.naturae.compute";
#[cfg(not(feature = "e2e"))]
#[cfg_attr(not(feature = "keychain"), allow(dead_code))]
const SERVICE: &str = PRODUCTION_SERVICE;
#[cfg(feature = "e2e")]
#[cfg_attr(not(feature = "keychain"), allow(dead_code))]
const SERVICE: &str = "wiki.naturae.compute.e2e";

/// Whether this crate was built with `e2e`, for crates that check at compile
/// time that they pass their own `e2e` feature on.
pub const E2E: bool = cfg!(feature = "e2e");

/// The keychain service of this build. Public so that the crates using this
/// one can test that their `e2e` feature reaches it.
pub fn service_name() -> &'static str {
    SERVICE
}

/// What a build without the keychain says.
#[cfg(not(feature = "keychain"))]
const NO_KEYCHAIN: &str = "this build of naturae has no OS keychain support: \
                           keep the token in a file with --token-file <path>";

#[cfg(not(feature = "keychain"))]
impl TokenStore for Keychain {
    fn load(&self, _slot: Slot) -> Result<Option<String>> {
        bail!(NO_KEYCHAIN)
    }
    fn save(&self, _slot: Slot, _token: &str) -> Result<()> {
        bail!(NO_KEYCHAIN)
    }
    fn delete(&self, _slot: Slot) -> Result<()> {
        bail!(NO_KEYCHAIN)
    }
}

#[cfg(feature = "keychain")]
impl Keychain {
    fn entry(slot: Slot) -> Result<keyring::Entry> {
        // Unit tests use `fake::MemoryStore`; a stray use fails loudly.
        #[cfg(test)]
        panic!(
            "tests must not touch the OS keychain (slot {})",
            slot.user()
        );
        #[cfg(not(test))]
        keyring::Entry::new(SERVICE, slot.user()).map_err(|e| anyhow!("keychain: {e}"))
    }
}

#[cfg(feature = "keychain")]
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

/// The token file of the program's data folder: `token` (`verifier-token`)
/// beside the state folders. A build without the keychain always keeps the
/// token there; the others only on a computer whose keychain cannot be used.
pub fn default_token_file(verifier: bool) -> Result<PathBuf> {
    let state = crate::work::default_state_dir(verifier)?;
    let dir = state
        .parent()
        .ok_or_else(|| anyhow!("could not find a data directory; use --token-file <path>"))?;
    Ok(dir.join(if verifier { "verifier-token" } else { "token" }))
}

/// The keychain first, and the data folder's token file where the keychain
/// cannot be used (a Linux computer without a Secret Service, for one), so
/// that such a computer can still be linked. A token is written to the file
/// only when the keychain refuses it.
pub struct KeychainOrFile<K: TokenStore = Keychain> {
    pub keychain: K,
    pub file: TokenFile,
}

impl KeychainOrFile {
    /// The keychain and the default token file of the slot.
    pub fn default_for(verifier: bool) -> Result<Self> {
        Ok(Self {
            keychain: Keychain,
            file: TokenFile(default_token_file(verifier)?),
        })
    }
}

impl<K: TokenStore> TokenStore for KeychainOrFile<K> {
    fn load(&self, slot: Slot) -> Result<Option<String>> {
        match self.keychain.load(slot) {
            Ok(Some(token)) => Ok(Some(token)),
            Ok(None) | Err(_) => self.file.load(slot),
        }
    }

    fn save(&self, slot: Slot, token: &str) -> Result<()> {
        if self.keychain.save(slot, token).is_ok() {
            return Ok(());
        }
        if let Some(dir) = self.file.0.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("could not create {}", dir.display()))?;
        }
        self.file.save(slot, token)
    }

    fn delete(&self, slot: Slot) -> Result<()> {
        let keychain = self.keychain.delete(slot);
        let file = self.file.delete(slot);
        match (keychain, file) {
            (Ok(()), file) => file,
            (Err(_), Ok(())) => Ok(()),
            (Err(e), Err(_)) => Err(e),
        }
    }
}

/// A token file named on the command line. It holds the token of one
/// connection: its first line names the slot (`volunteer` or `verifier`),
/// the second holds the token; a file of the token alone is a volunteer's.
/// Asking a file for the other slot is an error, never a silent reuse. On
/// Unix it is created `0600`, atomically, and refused when it belongs to
/// another user, when group or others can read it or when its last
/// component is a link. Leftover temporary files of an interrupted write
/// (`.<name>.<16 hex digits>.tmp`) are removed.
pub struct TokenFile(pub PathBuf);

/// Whether a token file with `mode`, owned by `uid`, may be used by a
/// process running as `euid`: its own, and nobody else may read or write it.
#[cfg(unix)]
fn file_is_private(mode: u32, uid: u32, euid: u32) -> bool {
    uid == euid && mode & 0o077 == 0
}

/// A token is 47 bytes; anything much longer is not a token file.
const MAX_TOKEN_FILE: u64 = 256;

impl TokenFile {
    fn describe(&self) -> String {
        self.0.display().to_string()
    }

    fn parent(&self) -> PathBuf {
        match self.0.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    /// Removes leftovers of an interrupted save of this file.
    fn remove_temps(&self) {
        let Some(name) = self.0.file_name().and_then(|n| n.to_str()) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(self.parent()) else {
            return;
        };
        for entry in entries.flatten() {
            let found = entry.file_name();
            let Some(found) = found.to_str() else {
                continue;
            };
            let ours = found
                .strip_prefix('.')
                .and_then(|f| f.strip_prefix(name))
                .and_then(|f| f.strip_prefix('.'))
                .and_then(|f| f.strip_suffix(".tmp"))
                .is_some_and(|token| {
                    token.len() == 16
                        && token
                            .bytes()
                            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                });
            if ours && entry.file_type().is_ok_and(|t| t.is_file()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

impl TokenStore for TokenFile {
    fn load(&self, slot: Slot) -> Result<Option<String>> {
        self.remove_temps();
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
            use std::os::unix::fs::MetadataExt;
            let meta = file
                .metadata()
                .with_context(|| format!("reading {}", self.describe()))?;
            // SAFETY: geteuid has no preconditions and cannot fail.
            let euid = unsafe { libc::geteuid() };
            if meta.uid() != euid {
                bail!(
                    "{} belongs to another user; link again with a file of your own",
                    self.describe()
                );
            }
            if !file_is_private(meta.mode(), meta.uid(), euid) {
                bail!(
                    "{} can be read by other users (mode {:o}); run `chmod 600` on it, or \
                     link again with a new file",
                    self.describe(),
                    meta.mode() & 0o777
                );
            }
        }
        let mut text = String::new();
        (&mut file)
            .take(MAX_TOKEN_FILE)
            .read_to_string(&mut text)
            .with_context(|| format!("reading {}", self.describe()))?;
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let (holder, token) = match lines.as_slice() {
            [] => return Ok(None),
            [token] => (Slot::Volunteer, *token),
            [name, token] if *name == slot.user() => (slot, *token),
            [name, token] if *name == slot.other().user() => (slot.other(), *token),
            _ => bail!("{} is not a token file of this program", self.describe()),
        };
        if holder != slot {
            bail!(
                "{} holds the token of the {} connection; use another file for the {} \
                 connection",
                self.describe(),
                holder.user(),
                slot.user()
            );
        }
        Ok(Some(token.to_string()))
    }

    fn save(&self, slot: Slot, token: &str) -> Result<()> {
        self.remove_temps();
        let parent = self.parent();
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
        let written = write_private(&temp, &format!("{}\n{token}", slot.user())).and_then(|()| {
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

    /// A keychain that is not there, as on a Linux computer without a
    /// Secret Service.
    struct NoKeychain;
    impl TokenStore for NoKeychain {
        fn load(&self, _: Slot) -> Result<Option<String>> {
            bail!("no keychain")
        }
        fn save(&self, _: Slot, _: &str) -> Result<()> {
            bail!("no keychain")
        }
        fn delete(&self, _: Slot) -> Result<()> {
            bail!("no keychain")
        }
    }

    #[test]
    fn without_a_keychain_the_token_goes_to_the_data_folder_file() {
        let dir = temp_dir("fallback");
        let store = KeychainOrFile {
            keychain: NoKeychain,
            file: TokenFile(dir.join("sub").join("token")),
        };
        // Not linked yet: nothing, and no error.
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        store.save(Slot::Volunteer, TOKEN).unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        store.delete(Slot::Volunteer).unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_working_keychain_is_used_and_the_file_never_written() {
        let dir = temp_dir("keychain-first");
        let keychain = TokenFile(dir.join("keychain"));
        let store = KeychainOrFile {
            keychain,
            file: TokenFile(dir.join("token")),
        };
        store.save(Slot::Volunteer, TOKEN).unwrap();
        assert!(!dir.join("token").exists());
        assert_eq!(store.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        std::fs::remove_dir_all(&dir).unwrap();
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
    fn a_token_file_serves_one_connection_only() {
        let dir = temp_dir("slot");
        let file = TokenFile(dir.join("token"));
        file.save(Slot::Volunteer, TOKEN).unwrap();
        let err = format!("{:#}", file.load(Slot::Verifier).unwrap_err());
        assert!(err.contains("volunteer"), "{err}");
        assert!(!err.contains(TOKEN), "{err}");
        assert_eq!(file.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        let other = TokenFile(dir.join("verifier-token"));
        other.save(Slot::Verifier, TOKEN).unwrap();
        assert!(other.load(Slot::Volunteer).is_err());
        assert_eq!(other.load(Slot::Verifier).unwrap().as_deref(), Some(TOKEN));
        // A file holding the bare token is a volunteer's.
        std::fs::write(dir.join("bare"), format!("{TOKEN}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join("bare"), std::fs::Permissions::from_mode(0o600))
                .unwrap();
        }
        let bare = TokenFile(dir.join("bare"));
        assert_eq!(bare.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        assert!(bare.load(Slot::Verifier).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn leftover_temporaries_of_the_token_file_are_removed() {
        let dir = temp_dir("temps");
        let ours = dir.join(".token.0123456789abcdef.tmp");
        let others = [
            ".token.tmp",
            ".other.0123456789abcdef.tmp",
            ".token.0123456789abcdeg.tmp",
            "token.0123456789abcdef.tmp",
        ];
        for name in [".token.0123456789abcdef.tmp"].iter().chain(&others) {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let file = TokenFile(dir.join("token"));
        assert_eq!(file.load(Slot::Volunteer).unwrap(), None);
        assert!(!ours.exists());
        std::fs::write(&ours, "x").unwrap();
        file.save(Slot::Volunteer, TOKEN).unwrap();
        assert!(!ours.exists());
        for name in others {
            assert!(dir.join(name).exists(), "{name} was removed");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_token_file_of_another_user_is_refused() {
        // Judged on the numbers: tests cannot chown.
        assert!(file_is_private(0o100600, 501, 501));
        assert!(!file_is_private(0o100600, 0, 501));
        assert!(!file_is_private(0o100640, 501, 501));
        assert!(!file_is_private(0o100602, 501, 501));
    }

    #[test]
    fn e2e_service_follows_the_feature() {
        if cfg!(feature = "e2e") {
            assert_eq!(service_name(), "wiki.naturae.compute.e2e");
        } else {
            assert_eq!(service_name(), "wiki.naturae.compute");
        }
    }

    #[test]
    fn e2e_builds_use_their_own_keychain_service() {
        if cfg!(feature = "e2e") {
            assert_ne!(SERVICE, PRODUCTION_SERVICE);
        } else {
            assert_eq!(SERVICE, PRODUCTION_SERVICE);
        }
    }

    #[cfg(feature = "keychain")]
    #[test]
    #[should_panic(expected = "tests must not touch the OS keychain")]
    fn tests_cannot_reach_the_os_keychain() {
        let _ = Keychain.load(Slot::Volunteer);
    }

    #[cfg(not(feature = "keychain"))]
    #[test]
    fn without_a_keychain_the_token_file_is_named() {
        let err = Keychain.load(Slot::Volunteer).unwrap_err().to_string();
        assert!(err.contains("--token-file"), "{err}");
        assert!(Keychain.save(Slot::Volunteer, TOKEN).is_err());
    }

    #[test]
    fn token_file_in_a_missing_folder_is_an_error() {
        let dir = temp_dir("missing");
        let file = TokenFile(dir.join("nope").join("token"));
        assert!(file.save(Slot::Volunteer, TOKEN).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
