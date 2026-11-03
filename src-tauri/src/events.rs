//! Typed events sent to the frontend. Listed in `lib.rs` so they appear in
//! `src/lib/bindings.ts`.

use serde::{Deserialize, Serialize};
use specta::Type;

/// The scanned projects changed: refetch them.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ProjectsChanged;

/// A service started, became ready, found its link or stopped: refetch services.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ServicesChanged;
