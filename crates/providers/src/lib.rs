//! AI provider layer: clients, streaming, model registry, credential storage.
//!
//! Providers are independent of the agent runtime. The agent talks to the
//! `ProviderManager`, which routes to per-kind HTTP clients.

pub mod client;
pub mod manager;
pub mod messages;
pub mod registry;
pub mod secrets;

pub use client::*;
pub use manager::*;
pub use messages::*;
pub use registry::*;
pub use secrets::*;
