//! Driven adapters: implementations of the application ports that talk to
//! the outside world (processes, files, HTTP, `SQLite`).

pub mod claude_cli;
pub mod edge_tts;
pub mod http;
pub mod process;
pub mod remotion;
pub mod wikimedia;

#[cfg(test)]
mod test_support;
