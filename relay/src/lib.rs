//! Limoniter's team relay (`limoniter-relay`): the team's own server, which Limoniter's Relay and Direct links use.
//!
//! On one TCP port, with TLS, it serves two things:
//! - **the mailbox**, a small JSON API under `/limoniter/v1/` (see `api.rs`): each member posts their sealed
//!   envelopes, and collects everyone's with a long poll, so delivery is close to instant and whoever is offline
//!   finds them waiting (for 14 days);
//! - **an iroh relay** at `/relay` (iroh-relay's own service, put inside our HTTP server), which carries the members'
//!   direct links when their computers can't reach each other, open only to pass holders.
//!
//! Beside it, on UDP, iroh's QUIC address discovery tells each member's Limoniter its own public address, so direct
//! links can be made through home routers.
//!
//! The server never sees inside an envelope: the team's key is made in Limoniter and never leaves the members'
//! computers. What it holds is a folder of plain files (`store.rs`), with each person's pass kept only as a hash
//! (`pass.rs`).
//!
//! It runs as the `limoniter-relay` program on a server (`cli.rs`, installed by `web/relay/install.sh`), in a
//! container (`relay/Dockerfile`), or inside Limoniter itself (Team › Host the relay here), through [`Server`].

pub mod certs;
pub mod cli;
pub mod pass;
pub mod settings;
pub mod store;
pub mod summary;
pub mod update;

mod access;
mod api;
mod archive;
mod serve;
mod util;

pub use pass::{PassLink, Passes};
pub use serve::{Running, Server};
pub use settings::Settings;
pub use util::civil;

/// This relay's version, the same as Limoniter's.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Limoniter's own QR code encoder (src/qr_code.rs), shared rather than copied: the relay prints each pass as a QR
// code made of text characters. It reaches for two things in Limoniter, given here in their simplest form.
#[allow(dead_code)]
#[path = "../../src/qr_code.rs"]
mod qr_code;

/// For the QR code encoder's one message: the relay's console is English only, so `tf!` is plain `format!`.
mod i18n {
    pub(crate) use std::format as tf;
}

/// For the QR code encoder's PNG, which the relay never makes, but which its tests check.
mod picture_resize {
    pub(crate) fn png_bytes(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
        crate::archive::png_rgba(width, height, rgba)
    }
}

#[cfg(test)]
mod tests;
