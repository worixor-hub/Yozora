//! yozora-core — browser state, address resolution, data model and persistence.

pub mod nav;
pub mod store;

pub use nav::{allowed, is_plain_http, resolve, to_https};
pub use store::{Data, Group, Link, Saved, Settings, Store, MAX_HISTORY};