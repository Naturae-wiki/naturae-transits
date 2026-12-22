//! The volunteer client of naturae.wiki: connecting a computer (`link`),
//! keeping its token (`token`), talking to the coordinator (`api`), fetching
//! light curves (`fetch`, `mast`) and the work loop (`work`), which reports
//! what it does as typed events (`events`), which can be written down
//! (`record`). The command line
//! (`naturae-transits`) uses it; so will the desktop app.

pub mod api;
pub mod events;
pub mod fetch;
#[cfg(test)]
#[path = "../tests/support/http_stub.rs"]
mod http_stub;
pub mod link;
pub mod mast;
pub mod record;
pub mod searches;
pub mod token;
pub mod work;
