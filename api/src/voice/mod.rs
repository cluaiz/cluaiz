//! Voice call state and per-generation cancellation.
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
mod endings;
pub mod failure;
#[cfg(test)]
mod failure_tests;
pub mod frames;
#[cfg(test)]
mod frames_tests;
pub mod jobs;
#[cfg(test)]
mod test_jobs;
pub mod language_match;
pub mod leases;
#[cfg(test)]
mod leases_tests;
pub mod playback;
#[cfg(test)]
mod playback_tests;
pub mod policy;
#[cfg(test)]
mod policy_tests;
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
pub mod turn;
#[cfg(test)]
mod turn_tests;
pub mod work;
