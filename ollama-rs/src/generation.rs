/// Modules related to generation tasks.
///
/// This file aggregates various submodules that handle different aspects
/// of generation tasks, including chat, completion, embeddings, images,
/// options, parameters, and tools.
pub mod chat;
pub mod completion;
pub mod embeddings;
pub mod images;
#[cfg(feature = "stream")]
pub(crate) mod ndjson;
pub mod parameters;
pub mod systemone;
pub mod tools;
