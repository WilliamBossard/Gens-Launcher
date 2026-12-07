//! HTTPS client, streamed & hash-verified downloads with domain allowlist,
//! Modrinth/CurseForge/Mojang proxies, Microsoft OAuth + Refresh, and sandboxed uploads.

mod apis;
mod download;
mod ms_auth;
mod upload;

pub use apis::{
    check_mod_updates, download_curseforge_files, fetch_curseforge, fetch_mojang_profile,
    fetch_mojang_raw_skin, search_modrinth, upload_mojang_skin,
};
pub use download::{download_file_stream, download_mrpack_files};
pub use ms_auth::{delete_msa_cache, login_microsoft, refresh_microsoft};
#[cfg(test)]
pub use upload::{is_approved_copy_source, is_valid_image_magic, is_valid_zip_magic};
pub use upload::{approve_copy_source, save_temp_copy, save_uploaded_bytes};

use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

pub fn build_http_client() -> Client {
    Client::builder()
        .user_agent(format!(
            "WilliamBossard/Gens-Launcher ({})",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .expect("reqwest client")
}

pub(crate) fn no_redirect_client() -> &'static Client {
    static CLIENT: std::sync::OnceLock<Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent(format!(
                "WilliamBossard/Gens-Launcher ({})",
                env!("CARGO_PKG_VERSION")
            ))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("reqwest no-redirect client")
    })
}

pub async fn check_internet(client: &Client) -> Value {
    let ok = client
        .head("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    json!(ok)
}