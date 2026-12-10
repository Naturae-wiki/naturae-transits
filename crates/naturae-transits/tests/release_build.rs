//! The program as volunteers get it (built without `e2e`): the test hooks
//! that name another server or bucket do not exist in it.
//!
//! Nothing here reaches a real service: the coordinator is reached through
//! a local proxy (`ALL_PROXY`) that refuses every connection and records
//! where it was asked to go.

#![cfg(not(feature = "e2e"))]

#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Output};

use http_stub::{Reply, Stub};

const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";

/// The program, with no proxy or test variable inherited from the caller.
fn program() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_naturae-transits"));
    for name in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "NO_PROXY",
        "no_proxy",
        "NATURAE_SERVER",
        "NATURAE_BUCKET",
    ] {
        command.env_remove(name);
    }
    command
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-release-{tag}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn server_and_bucket_options_do_not_exist() {
    for option in ["--server", "--bucket"] {
        let output = program()
            .args([option, "http://127.0.0.1:9/", "status"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{option}");
        let text = stderr(&output);
        assert!(
            text.contains(&format!("unexpected argument '{option}'")),
            "{text}"
        );
    }
}

#[test]
fn server_and_bucket_variables_are_ignored() {
    let dir = TempDir::new("env");
    let token = dir.0.join("token");
    std::fs::write(&token, format!("volunteer\n{TOKEN}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    // A coordinator and a bucket that would answer, and the proxy every
    // request to a public host goes through.
    let site = Stub::start(HashMap::from([(
        "/api/v1/compute/me".to_string(),
        Reply::ok("{}"),
    )]));
    let bucket = Stub::start(HashMap::new());
    let proxy = Stub::start(HashMap::new());
    let output = program()
        .args(["status", "--token-file"])
        .arg(&token)
        .env("NATURAE_SERVER", site.base())
        .env("NATURAE_BUCKET", bucket.base())
        .env("ALL_PROXY", proxy.base())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(site.seen().is_empty(), "{:?}", site.seen());
    assert!(bucket.seen().is_empty(), "{:?}", bucket.seen());
    // The request went to the compiled coordinator, and only there.
    assert_eq!(proxy.seen(), vec!["CONNECT naturae.wiki:443".to_string()]);
    assert!(!stderr(&output).contains(TOKEN));
}
