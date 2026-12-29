//! scrapper — music collection enrichment, as a macOS app and a command line.
//!
//! Library crate holding everything both share (config, db, ops, sanitize). `src/main.rs` is
//! the clap CLI; the app (`desktop/`) links this crate and sits on [`workbench`].

pub mod cli;
pub mod config;
pub mod credits;
pub mod db;
pub mod formats;
pub mod logging;
pub mod ops;
pub mod output;
pub mod sanitize;
pub mod services;
pub mod upscale;
pub mod util;
pub mod workbench;

pub use config::Config;
pub use db::Db;
