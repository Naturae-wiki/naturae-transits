//! The Naturae desktop app. The work is `naturae-client`'s loop, run on a
//! thread of this process ([`runner`]); its events update a plain
//! [`model::Model`]; the screens draw the model with iced ([`app`],
//! [`view`], [`screens`]). `main.rs` reads the arguments, chooses where the
//! token is kept, and starts the window.
//!
//! Nothing in this library opens the OS keychain: the token store is
//! handed in by `main.rs` (tests/keychain.rs checks it).

pub mod app;
pub mod brand;
pub mod chart;
pub mod fixtures;
pub mod history;
pub mod icons;
pub mod instance;
pub mod keys;
pub mod login;
pub mod mark;
pub mod model;
pub mod platform;
pub mod preview;
pub mod report_view;
pub mod rules;
pub mod runner;
pub mod screens;
pub mod searches;
pub mod settings;
pub mod shot;
pub mod star_icon;
pub mod style;
pub mod text;
pub mod tray;
pub mod view;
pub mod wiki;

// A demo build must use the e2e keychain service and the loopback site and
// bucket, never the real ones: its feature must reach naturae-client.
#[cfg(feature = "e2e")]
const _: () = assert!(
    naturae_client::token::E2E,
    "the e2e feature must reach naturae-client"
);
