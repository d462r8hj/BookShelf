//! BookShelf core.
//!
//! Everything the apps share: the data model, the Komga, Calibre-Web, OPDS and
//! KOReader sync clients, and the local library with its sync rules.
//!
//! The core has no network stack of its own. Each app passes in an
//! [`HttpTransport`] (OkHttp on Android, URLSession on Apple platforms), so the
//! crate stays pure Rust and builds for every target without native TLS.

uniffi::setup_scaffolding!();

mod calibre;
mod client;
mod error;
mod http;
mod komga;
mod kosync;
mod md5;
mod model;
#[cfg(feature = "native-http")]
pub mod native;
mod opds;
mod store;

pub use client::{ServerClient, normalize_server_url};
pub use error::CoreError;
pub use http::{HttpHeader, HttpRequest, HttpResponse, HttpTransport};
pub use kosync::koreader_digest;
pub use model::*;
pub use store::{BookLibrary, ServerStore};

/// Version of the core, for the apps' About screens.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
