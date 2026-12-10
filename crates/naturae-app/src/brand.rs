//! The product's name and the fixed identifiers. Nothing else spells the
//! name: window titles and every sentence take it from here. The folders,
//! the keychain service and the bundle identifier never derive from it
//! (plan, D9): they must not move when the name changes.

use naturae_client::api::ClientName;

/// The name people read (working name, decision D10).
pub const PRODUCT_NAME: &str = "Naturae";
/// The short form, where the full name does not fit.
pub const PRODUCT_SHORT: &str = "Naturae";
/// The macOS bundle identifier, fixed now (D9).
pub const BUNDLE_ID: &str = "wiki.naturae.desktop";
/// How the app names itself to the site (`ClientInfo.client` and the
/// `User-Agent`); never the product name.
pub const CLIENT_NAME: ClientName = ClientName {
    name: "naturae-desktop",
    version: env!("CARGO_PKG_VERSION"),
};
