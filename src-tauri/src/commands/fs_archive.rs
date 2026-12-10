//! Filesystem, hashing, NBT, archive (ZIP/TAR), and sandboxed file upload commands.

use super::wrap_success_result;
use crate::{archive, crypto, encoding, fs_ops, nbt, network, sandbox};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::AppHandle;

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ZipBatchItem {
    Path(String),
    Object { path: String },
}

#[tauri::command]
pub async fn cmd_hash_file(file_path: String, algo: Option<String>) -> Result<Value, String> {
    let algo = algo.unwrap_or_else(|| "sha256".into());
    tokio::task::spawn_blocking(move || {
        let safe = sandbox::assert_read_sandbox_opts(&file_path, true, false)?;
        match crypto::hash_file(&safe, &algo) {
            Ok(h) => Ok(json!({ "success": true, "hash": h })),
            Err(e) => Ok(json!({ "success": false, "error": e })),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_extract_zip(
    app: AppHandle,
    zip_path: String,
    dest_dir: String,
) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || {
        archive::extract_zip_with_progress(Some(&app), &zip_path, &dest_dir)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_extract_tar(archive_path: String, dest_dir: String) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || archive::extract_tar(&archive_path, &dest_dir))
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_compress_folder(
    app: AppHandle,
    src: String,
    dest: String,
    exclude: Option<Vec<String>>,
) -> Result<Value, String> {
    let excl = exclude.unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || {
        archive::compress_folder(Some(&app), &src, &dest, &excl)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_read_zip_text(
    zip_path: String,
    entry_names: Vec<String>,
) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || archive::read_zip_text(&zip_path, &entry_names))
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrap_success_result(res))
}

#[tauri::command]
pub async fn cmd_read_zip_text_batch(
    items: Vec<ZipBatchItem>,
    entry_names: Vec<String>,
) -> Result<Value, String> {
    let vals: Vec<Value> = items
        .into_iter()
        .filter_map(|it| serde_json::to_value(it).ok())
        .collect();
    tokio::task::spawn_blocking(move || archive::read_zip_text_batch(&vals, &entry_names))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_read_secure_json(file_path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || crypto::read_secure_json(&file_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_write_secure_json(file_path: String, data: Value) -> Result<(), String> {
    tokio::task::spawn_blocking(move || crypto::write_secure_json(&file_path, &data))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_auto_backup_instance(
    app: AppHandle,
    inst_dir: String,
    limit: Option<usize>,
) -> Result<Value, String> {
    let keep = limit.unwrap_or(5);
    tokio::task::spawn_blocking(move || archive::auto_backup_instance(Some(&app), &inst_dir, keep))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_fs_exists(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_exists(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_read_file(path: String, encoding: Option<String>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_read_file(&path, encoding.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_read_tail(path: String, max_bytes: Option<u64>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_read_tail(&path, max_bytes))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_write_file(
    path: String,
    data: Value,
    encoding: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_write_file(&path, &data, encoding.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_append_file(
    path: String,
    data: Value,
    encoding: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_append_file(&path, &data, encoding.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_readdir(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_readdir(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_stat(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_stat(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_mkdir(path: String, recursive: Option<bool>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_mkdir(&path, recursive.unwrap_or(true)))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_rm(
    path: String,
    recursive: Option<bool>,
    force: Option<bool>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        fs_ops::fs_rm(&path, recursive.unwrap_or(true), force.unwrap_or(true))
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_unlink(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_unlink(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_rename(old_path: String, new_path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_rename(&old_path, &new_path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_copy_file(src: String, dest: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_copy_file(&src, &dest))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_cp(src: String, dest: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_cp(&src, &dest))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_access(path: String) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_access(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_fs_chmod(path: String, mode: Option<Value>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || fs_ops::fs_chmod(&path, mode.as_ref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cmd_hash_buffer(
    algo: Option<String>,
    buffer_b64: Option<String>,
    buffer: Option<Vec<u8>>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        const MAX_HASH_BUFFER_BYTES: usize = 32 * 1024 * 1024;
        let algo = algo.unwrap_or_else(|| "sha256".into());
        let bytes = if let Some(b64) = buffer_b64 {
            if b64.len() > (MAX_HASH_BUFFER_BYTES / 3 + 2) * 4 {
                return Ok(
                    json!({ "success": false, "error": "Buffer trop volumineux (> 32 Mo). Utilisez hash-file." }),
                );
            }
            encoding::base64_decode(&b64)?
        } else {
            buffer.unwrap_or_default()
        };
        if bytes.len() > MAX_HASH_BUFFER_BYTES {
            return Ok(
                json!({ "success": false, "error": "Buffer trop volumineux (> 32 Mo). Utilisez hash-file." }),
            );
        }
        match crypto::hash_bytes(&bytes, &algo) {
            Ok(h) => Ok(json!({ "success": true, "hash": h })),
            Err(e) => Ok(json!({ "success": false, "error": e })),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cmd_nbt_parse(
    data_b64: Option<String>,
    data: Option<Vec<u8>>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        const MAX_NBT_INPUT_BYTES: usize = 5 * 1024 * 1024;
        let bytes = if let Some(b64) = data_b64 {
            if b64.len() > (MAX_NBT_INPUT_BYTES / 3 + 2) * 4 {
                return Ok(
                    json!({ "success": false, "error": "Fichier NBT trop volumineux (> 5 Mo)." }),
                );
            }
            encoding::base64_decode(&b64)?
        } else {
            data.unwrap_or_default()
        };
        if bytes.len() > MAX_NBT_INPUT_BYTES {
            return Ok(
                json!({ "success": false, "error": "Fichier NBT trop volumineux (> 5 Mo)." }),
            );
        }
        match nbt::parse_nbt(&bytes) {
            Ok(parsed) => Ok(json!({ "success": true, "data": { "parsed": parsed } })),
            Err(e) => Ok(json!({ "success": false, "error": e })),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cmd_nbt_write(root: Value, gzip: Option<bool>) -> Result<Value, String> {
    let res = if gzip.unwrap_or(false) {
        nbt::write_nbt_gzip(&root)
    } else {
        nbt::write_nbt(&root)
    };
    match res {
        Ok(bytes) => Ok(json!({
            "success": true,
            "dataB64": encoding::base64_encode(&bytes)
        })),
        Err(e) => Ok(json!({ "success": false, "error": e })),
    }
}

fn copy_to_sandbox_inner(
    is_image: bool,
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Result<Value, String> {
    let dn = dest_name.as_deref().unwrap_or("file");
    let sd = sub_dir.as_deref().unwrap_or("imports");
    if let Some(b64) = bytes_b64 {
        network::save_uploaded_bytes(&b64, dn, sd, is_image)
    } else {
        network::save_temp_copy(src_path.as_deref().unwrap_or(""), dn, sd, is_image)
    }
}

#[tauri::command]
pub async fn cmd_copy_image_to_sandbox(
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Value {
    tokio::task::spawn_blocking(move || {
        wrap_success_result(copy_to_sandbox_inner(
            true, src_path, bytes_b64, dest_name, sub_dir,
        ))
    })
    .await
    .unwrap_or_else(|e| json!({ "success": false, "error": e.to_string() }))
}

#[tauri::command]
pub async fn cmd_copy_file_to_sandbox(
    src_path: Option<String>,
    bytes_b64: Option<String>,
    dest_name: Option<String>,
    sub_dir: Option<String>,
) -> Value {
    tokio::task::spawn_blocking(move || {
        wrap_success_result(copy_to_sandbox_inner(
            false, src_path, bytes_b64, dest_name, sub_dir,
        ))
    })
    .await
    .unwrap_or_else(|e| json!({ "success": false, "error": e.to_string() }))
}

#[tauri::command]
pub async fn cmd_bootstrap_storage() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| {
        let root = sandbox::safe_data_dir();
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(root.join("instances")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(root.join("locales")).map_err(|e| e.to_string())?;

        let settings_path = root.join("settings.json");
        let has_settings_file = settings_path.is_file();

        let read_opt = |p: &std::path::Path| -> Value {
            if !p.is_file() {
                return Value::Null;
            }
            crypto::read_secure_json(&p.to_string_lossy()).unwrap_or(Value::Null)
        };

        Ok(json!({
            "hasSettingsFile": has_settings_file,
            "settings": read_opt(&settings_path),
            "instances": read_opt(&root.join("instances.json")),
            "cfApiKey": read_opt(&root.join("cf_api_key.enc")),
            "accounts": read_opt(&root.join("accounts.json")),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}
