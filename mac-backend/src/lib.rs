//! Headless backend of AIRoute for macOS: NDJSON over stdio. The protocol is described in docs/mac/ipc.md.

pub mod demo;
pub mod options;
pub mod protocol;
#[cfg(unix)]
pub mod real;
pub mod view;
