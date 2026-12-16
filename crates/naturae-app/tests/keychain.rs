//! The app never reaches the real OS keychain from a test or a demo build.
//!
//! - With the `e2e` feature (the demo build), the keychain service is the
//!   end-to-end one: the feature reaches naturae-client. Run it both ways,
//!   `cargo test -p naturae-app --test keychain`, and the same with
//!   `--features e2e`.
//! - Nothing in the library opens the keychain: only `main.rs` names
//!   `Keychain`, and only in the build without `e2e`. Tests use the library
//!   and hand in their own token store, or none.

#[test]
fn app_e2e_build_uses_the_e2e_service() {
    let service = naturae_client::token::service_name();
    if cfg!(feature = "e2e") {
        assert_eq!(service, "wiki.naturae.compute.e2e");
    } else {
        assert_eq!(service, "wiki.naturae.compute");
    }
}

fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn only_main_names_the_keychain() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    assert!(files.len() > 5, "{files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let named = text.contains("Keychain") || text.contains("keyring");
        if file.ends_with("main.rs") {
            // Once, in the plain build's set-up.
            assert_eq!(text.matches("token::Keychain").count(), 1, "{file:?}");
        } else {
            assert!(!named, "{} names the keychain", file.display());
        }
    }
}
