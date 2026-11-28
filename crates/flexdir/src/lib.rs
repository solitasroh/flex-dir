//! flexdir. The window crate. So far it holds the executor: the threads that run the
//! core's `Effect::Io` and post the replies back.
#[cfg(windows)]
pub mod exec;
#[cfg(windows)]
mod panics;
