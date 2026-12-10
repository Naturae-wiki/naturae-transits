//! The test-only switches exist only in the demo build (feature `e2e`), and
//! there they are all required, so neither build can be pointed at the
//! wrong site by accident. Each case ends at the arguments, before any
//! window, token or request.

use std::process::{Command, Output};

fn app(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_naturae-app"));
    for name in [
        "NATURAE_SERVER",
        "NATURAE_BUCKET",
        "ALL_PROXY",
        "HTTPS_PROXY",
    ] {
        command.env_remove(name);
    }
    command.args(args).output().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[cfg(not(feature = "e2e"))]
#[test]
fn plain_build_refuses_test_switches() {
    for option in [
        "--server",
        "--bucket",
        "--token-file",
        "--state-dir",
        "--read",
        "--tour",
    ] {
        let output = app(&[option, "http://127.0.0.1:9/"]);
        assert_eq!(output.status.code(), Some(2), "{option}");
        let text = stderr(&output);
        assert!(
            text.contains(&format!("unexpected argument '{option}'")),
            "{text}"
        );
    }
}

#[cfg(feature = "e2e")]
#[test]
fn demo_build_needs_all_four_switches() {
    for args in [
        &[][..],
        &["--server", "http://127.0.0.1:9/"][..],
        &[
            "--server",
            "http://127.0.0.1:9/",
            "--bucket",
            "http://127.0.0.1:8/",
            "--token-file",
            "/nonexistent",
        ][..],
    ] {
        let output = app(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            stderr(&output).contains("test site on this computer"),
            "{args:?}"
        );
    }
}

#[cfg(feature = "e2e")]
#[test]
fn a_picture_of_the_wiki_needs_a_local_site() {
    // `--read` asks the site for the wiki's lists: never another site
    // than one on this computer, and never without saying which.
    let output = app(&[
        "--screenshot",
        "/nonexistent/x.png",
        "--read",
        "home",
        "--server",
        "https://naturae.wiki/",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("must be http://127.0.0.1:<port>/"),
        "{}",
        stderr(&output)
    );
    let output = app(&["--screenshot", "/nonexistent/x.png", "--read", "home"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--read goes with"));
    let output = app(&[
        "--screenshot",
        "/nonexistent/x.png",
        "--read",
        "elsewhere",
        "--server",
        "http://127.0.0.1:9/",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--read takes"));
}

#[cfg(feature = "e2e")]
#[test]
fn demo_build_refuses_a_site_that_is_not_local() {
    let output = app(&[
        "--server",
        "https://naturae.wiki/",
        "--bucket",
        "http://127.0.0.1:8/",
        "--token-file",
        "/nonexistent",
        "--state-dir",
        "/nonexistent",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("must be http://127.0.0.1:<port>/"));
}

#[test]
fn a_screenshot_needs_a_recorded_state() {
    let output = app(&["--screenshot", "/nonexistent/x.png"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--screenshot and --fixture go together"));
    let output = app(&[
        "--screenshot",
        "/nonexistent/x.png",
        "--fixture",
        "nonsense",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("no state named nonsense"));
}
