//! Extended Rust unit & static security/parity test suite, split by domain.

use crate::sandbox;
use std::path::Path;
use std::sync::Mutex;

mod part_core_and_horizon;
mod part_network_fs;
mod part_parity;

static TEST_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn with_temp_sandbox<F: FnOnce(&Path)>(f: F) {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = std::env::temp_dir().join(format!("gens_launcher_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    sandbox::set_test_data_dir(Some(tmp.clone()));
    f(&tmp);
    sandbox::set_test_data_dir(None);
    let _ = std::fs::remove_dir_all(&tmp);
}
