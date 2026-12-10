//! Packager.toml says what the program says: the name people read, the
//! fixed identifier and the version; and every file it names exists.

use std::path::Path;

use naturae_app::brand;

const CONFIG: &str = include_str!("../Packager.toml");

/// The value of `key = "value"` at the start of a line.
fn field(key: &str) -> &'static str {
    let start = format!("{key} = \"");
    CONFIG
        .lines()
        .find_map(|line| line.strip_prefix(start.as_str())?.strip_suffix('"'))
        .unwrap_or_else(|| panic!("Packager.toml has no {key}"))
}

#[test]
fn packager_name_matches_product_name() {
    assert_eq!(field("product-name"), brand::PRODUCT_NAME);
    assert_eq!(field("identifier"), brand::BUNDLE_ID);
    assert_eq!(field("version"), env!("CARGO_PKG_VERSION"));
    assert_eq!(field("name"), env!("CARGO_PKG_NAME"));
}

#[test]
fn packager_files_exist() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut named: Vec<&str> = CONFIG
        .lines()
        .filter_map(|line| line.trim().strip_prefix("{ src = \""))
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(named.len(), 5, "the resources are read");
    named.push("assets/icon/icon.icns");
    assert!(CONFIG.contains(r#"icons = ["assets/icon/icon.icns"]"#));
    for file in named {
        assert!(here.join(file).is_file(), "{file} is missing");
    }
}
