//! The Core of the private cloud: one program with one HTTP API on top of Postgres.

pub mod api;
mod backup;
mod ceremony;
pub mod command;
mod configuration;
pub mod database;
pub mod logging;
mod one_time_code;
pub mod passkey;
mod recovery;
mod registration;
mod secret;
mod session;
pub mod setup;
mod sign_in;
mod sync;
mod user;
pub mod web_app;
