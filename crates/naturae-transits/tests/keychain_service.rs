//! The keychain service the program uses follows this crate's `e2e`
//! feature. The token code lives in `naturae-client`; if this crate did not
//! pass `e2e` on to it, an end-to-end build would read and write the real
//! keychain item. Run it both ways:
//!
//!   cargo test -p naturae-transits --test keychain_service
//!   cargo test -p naturae-transits --test keychain_service --features e2e

#[test]
fn cli_e2e_build_uses_the_e2e_service() {
    let service = naturae_client::token::service_name();
    if cfg!(feature = "e2e") {
        assert_eq!(service, "wiki.naturae.compute.e2e");
    } else {
        assert_eq!(service, "wiki.naturae.compute");
    }
}
