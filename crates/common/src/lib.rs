//! Shared types for OpenDive: actions, capabilities, configuration, errors.

pub mod action;
pub mod capabilities;
pub mod error;
pub mod event;
pub mod provider;
pub mod settings;

pub use action::*;
pub use capabilities::*;
pub use error::*;
pub use event::*;
pub use provider::*;
pub use settings::*;
