//! Full native Rust Minecraft Launcher (Vanilla / Fabric / Quilt / Forge / NeoForge),
//! ForgeWrapper support, Mojang rule/arch evaluation, retry downloads, Java scanner,
//! Adoptium installer (SHA-256 verified), and Forge installer runner.

mod download;
mod forge;
mod java;
mod launch;
mod launch_prepare;
mod launch_utils;
mod rules;

pub use download::{ensure_fabric_or_quilt_profile, get_mojang_versions, verify_repair_instance};
pub use forge::{prepare_forge_installer, run_forge_installer};
pub use java::{
    check_java, delete_java, detect_required_java_version, find_managed_java,
    get_managed_java_status, install_adoptium_java, scan_java_versions_with_opts,
};
pub use launch::GameManager;

#[cfg(test)]
pub use java::scan_java_versions;
#[cfg(test)]
pub use launch_utils::{log4j_mitigation_spec, redact_secret};
pub use rules::parse_mc_version;
#[cfg(test)]
pub use rules::{
    eval_rules_full, is_modern_forge, lib_coord_key, maven_coord_to_path, should_skip_lib,
    substitute_vars,
};
