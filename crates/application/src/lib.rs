//! Use cases and port traits. Depends only on the domain crate.
//!
//! Ports are the interfaces the application needs from the outside world
//! (LLM, narrator, renderer, storage...). Adapters in `crates/adapters`
//! implement them; tests use fakes.

pub mod ports;

pub use shortwright_domain as domain;
