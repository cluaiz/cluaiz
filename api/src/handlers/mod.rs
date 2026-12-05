//! 📦 API Handlers Subsystem (`api/src/handlers/mod.rs`)
//! Modular domain controllers for Cluaiz API gateway.

pub mod audio;
pub mod chat;
pub mod health;
pub mod metrics;
pub mod embeddings;
pub mod embedding_index;
pub mod models;
pub mod ollama;

pub mod ingest;
