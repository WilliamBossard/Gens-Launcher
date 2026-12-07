//! Typed Tauri v2 commands (`#[tauri::command]`) with compile-time Serde argument validation.
//! Called directly from `frontend/src/tauri/client.ts` for all IPC domains.

mod app_window;
mod fs_archive;
mod game_java;
mod horizon;
mod network_auth;
mod system_ui;

pub use app_window::*;
pub use fs_archive::*;
pub use game_java::*;
pub use horizon::*;
pub use network_auth::*;
pub use system_ui::*;

use serde_json::{Value, json};

pub(super) fn wrap_success_result(res: Result<Value, String>) -> Value {
    match res {
        Ok(v) => v,
        Err(e) => json!({ "success": false, "error": e }),
    }
}
