//! Full native Rust Minecraft Launcher (Vanilla / Fabric / Quilt / Forge / NeoForge),
//! ForgeWrapper support, Mojang rule/arch evaluation, retry downloads, Java scanner,
//! Adoptium installer (SHA-256 verified), and Forge installer runner.

mod download;
mod forge;
mod java;
mod launch;
mod rules;

pub use forge::run_forge_installer;
pub use java::{check_java, delete_java, install_adoptium_java, scan_java_versions_with_opts};
pub use launch::GameManager;

#[cfg(test)]
pub use java::scan_java_versions;
#[cfg(test)]
pub use launch::{log4j_mitigation_spec, redact_secret};
#[cfg(test)]
pub use rules::{
    eval_rules_full, is_modern_forge, lib_coord_key, maven_coord_to_path, parse_mc_version,
    should_skip_lib, substitute_vars,
};
