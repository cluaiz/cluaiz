//! Voice call state and per-generation cancellation.
/// Told once when the Engine shuts down: a client that waits for events gets its answer now, so an
/// open request does not hold the shutdown
pub static CLOSING: tokio::sync::Notify = tokio::sync::Notify::const_new();
pub mod board;
#[cfg(test)]
mod test_board;
pub mod call;
#[cfg(test)]
mod call_tests;
pub mod capabilities;
#[cfg(test)]
mod capabilities_tests;
pub mod certainty;
#[cfg(test)]
mod certainty_tests;
pub mod commands;
#[cfg(test)]
mod commands_tests;
pub mod echo;
#[cfg(test)]
mod test_echo;
mod endings;
pub mod failure;
#[cfg(test)]
mod failure_tests;
pub mod frames;
#[cfg(test)]
mod frames_tests;
pub mod hearing;
#[cfg(test)]
mod hearing_tests;
pub mod job_tools;
#[cfg(test)]
mod test_job_tools;
pub mod jobs;
#[cfg(test)]
mod test_jobs;
pub mod language_match;
pub mod leases;
#[cfg(test)]
mod leases_tests;
pub mod names;
pub mod playback;
#[cfg(test)]
mod playback_tests;
pub mod policy;
#[cfg(test)]
mod policy_tests;
pub mod reading;
#[cfg(test)]
mod test_reading;
pub mod refusal;
#[cfg(test)]
mod refusal_tests;
pub mod requests;
#[cfg(test)]
mod requests_tests;
pub mod sentences;
#[cfg(test)]
mod sentences_tests;
pub mod session;
#[cfg(test)]
mod session_tests;
pub mod spoken;
#[cfg(test)]
mod spoken_tests;
#[cfg(test)]
mod test_work;
pub mod talk;
#[cfg(test)]
mod test_talk;
pub mod turn;
#[cfg(test)]
mod turn_tests;
pub mod unsaid;
#[cfg(test)]
mod test_unsaid;
pub mod work;
