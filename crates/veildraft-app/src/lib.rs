//! Shared session, workflow and command DTOs. Platform shells supply event sinks.
#![forbid(unsafe_code)]
pub mod doc;
pub mod dto;
pub mod error;
pub mod project;
pub mod settings;
pub mod state;

pub type Channel<T> = std::sync::Arc<dyn Fn(T) + Send + Sync>;
pub mod mobile;
