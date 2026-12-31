//! One test binary, so all tests share one Postgres container.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod authenticator;
mod backup;
mod backup_service;
mod command_line;
mod contract;
mod database;
mod http;
mod logs;
mod merge;
mod merge_random;
mod postgres;
mod recovery;
mod sessions;
mod setup;
mod sign_in;
mod sync;
mod web_app;
