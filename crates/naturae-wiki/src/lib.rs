//! The wiki of naturae.wiki, for the desktop app: what the reading API
//! sends ([`types`]) and a client that asks for it politely ([`api`]).
//! Nothing here draws: the app's `wiki` module does.
//!
//! The client talks to one site only, [`api::SITE`] (or, in tests and the
//! demo build, a site on this computer). Every address it asks for or
//! hands to the browser is built from that base, never from an answer.

pub mod api;
/// A page's HTML as blocks the app can draw.
pub mod blocks;
/// A formula's TeX as an SVG drawing.
pub mod math;
pub mod types;

// A demo build must be able to name the loopback site, and only a demo
// build: the flag tells the app's own check that the feature arrived.
/// True in a build that may name a site on this computer.
pub const LOCAL_SITES: bool = cfg!(any(feature = "e2e", feature = "local-server"));
