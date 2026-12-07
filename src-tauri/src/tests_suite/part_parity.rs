#![allow(unused_imports)]
use super::with_temp_sandbox;
use crate::{
    app_setup, archive, crypto, discord, encoding, fs_ops, game, game_validation, horizon, nbt,
    network, ping, sandbox, system, updater,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::IpAddr;
use std::path::Path;

#[test]
fn test_updater_manifests_and_public_key_pin() {
    let linux_yml =
        "version: 2.0.0\npath: Gens-Launcher_2.0.0_amd64.AppImage\nsha512: xyz==\nsize: 12345678\n";
    let info = updater::parse_electron_yml(linux_yml).unwrap();
    assert_eq!(info.version, "2.0.0");
    assert_eq!(info.path, "Gens-Launcher_2.0.0_amd64.AppImage");
    assert_eq!(info.sha512, "xyz==");
    assert_eq!(info.size, 12345678);

    // Incomplete manifest must return None
    assert!(updater::parse_electron_yml("version: 2.0.0\n").is_none());

    // Repo public.key (LF-normalized) must match pinned APT_KEY_SHA256
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pub_key_path = manifest_dir.join("..").join("public.key");
    let raw = std::fs::read_to_string(&pub_key_path).expect("public.key missing");
    let lf_bytes = raw.replace("\r\n", "\n");
    let sha = crypto::hash_bytes(lf_bytes.as_bytes(), "sha256").unwrap();
    assert_eq!(
        sha,
        "9d9f654a0455664fdd3ce1b4fcdccf424fe3bd17614cc9c5ba5133710a7d8cd0"
    );
}

// ---------------------------------------------------------------------------
// 7. Static IPC Channel Parity & Strict CSP Audit
// ---------------------------------------------------------------------------

fn extract_js_set_strings(src: &str, set_name: &str) -> Vec<String> {
    let decl_pos = src
        .find(&format!("const {}", set_name))
        .expect("channel set not found");
    let open_rel = src[decl_pos..]
        .find("([")
        .expect("channel set opening not found");
    let start = decl_pos + open_rel + 2;
    let end = src[start..].find("]);").expect("channel set end not found") + start;
    let body = &src[start..end];
    let mut out = Vec::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut s = String::new();
            for ch in chars.by_ref() {
                if ch == '"' {
                    break;
                }
                s.push(ch);
            }
            out.push(s);
        }
    }
    out
}

#[test]
fn test_ipc_channel_parity_bridge_vs_rust() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bridge = std::fs::read_to_string(manifest_dir.join("../frontend/src/tauri/client.ts"))
        .expect("tauri/client.ts missing");
    let main_rs =
        std::fs::read_to_string(manifest_dir.join("src/main.rs")).expect("main.rs missing");
    let commands_rs: String = std::fs::read_dir(manifest_dir.join("src/commands"))
        .expect("src/commands dir missing")
        .flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("rs"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .collect::<Vec<_>>()
        .join("\n");

    // Extract TYPED_COMMANDS mapping: channel -> cmd_name
    let typed_start = bridge
        .find("const TYPED_COMMANDS")
        .expect("TYPED_COMMANDS not found");
    let typed_end = bridge[typed_start..]
        .find("};")
        .expect("TYPED_COMMANDS end not found")
        + typed_start;
    let typed_block = &bridge[typed_start..typed_end];

    let typed_fs_start = bridge
        .find("const TYPED_FS_COMMANDS")
        .expect("TYPED_FS_COMMANDS not found");
    let typed_fs_end = bridge[typed_fs_start..]
        .find("};")
        .expect("TYPED_FS_COMMANDS end not found")
        + typed_fs_start;
    let typed_fs_block = &bridge[typed_fs_start..typed_fs_end];

    let invoke_channels = extract_js_set_strings(&bridge, "VALID_INVOKE_CHANNELS");
    assert!(!invoke_channels.is_empty());
    for ch in &invoke_channels {
        let needle = format!("\"{}\"", ch);
        let search_block = if ch.starts_with("fs:") {
            typed_fs_block
        } else {
            typed_block
        };
        if let Some(pos) = search_block.find(&format!("\"{}\":", ch)) {
            let slice = &search_block[pos..];
            let cmd_marker = "tauriInvoke(\"";
            let cmd_start = slice
                .find(cmd_marker)
                .expect("tauriInvoke missing in TYPED_COMMANDS")
                + cmd_marker.len();
            let cmd_end = slice[cmd_start..].find('"').expect("closing quote missing") + cmd_start;
            let cmd_name = &slice[cmd_start..cmd_end];
            assert!(
                commands_rs.contains(&format!("fn {}(", cmd_name)),
                "Commande typée manquante dans commands.rs : {} (canal {})",
                cmd_name,
                ch
            );
            assert!(
                main_rs.contains(&format!("commands::{}", cmd_name)),
                "Commande typée non enregistrée dans main.rs : {} (canal {})",
                cmd_name,
                ch
            );
        } else {
            assert!(
                main_rs.contains(&needle),
                "Canal invoke manquant dans main.rs : {}",
                ch
            );
        }
    }

    // Raw crypto primitives must NOT be exposed in ipc_invoke
    assert!(!main_rs.contains("\"encrypt-string\""));
    assert!(!main_rs.contains("\"decrypt-string\""));

    let typed_send_start = bridge
        .find("const TYPED_SEND_COMMANDS")
        .expect("TYPED_SEND_COMMANDS not found");
    let typed_send_end = bridge[typed_send_start..]
        .find("};")
        .expect("TYPED_SEND_COMMANDS end not found")
        + typed_send_start;
    let typed_send_block = &bridge[typed_send_start..typed_send_end];

    let send_channels = extract_js_set_strings(&bridge, "VALID_SEND_CHANNELS");
    assert!(!send_channels.is_empty());
    for ch in &send_channels {
        let pos = typed_send_block
            .find(&format!("\"{}\":", ch))
            .unwrap_or_else(|| panic!("Canal send manquant dans TYPED_SEND_COMMANDS : {}", ch));
        let slice = &typed_send_block[pos..];
        let cmd_marker = "tauriInvoke(\"";
        let cmd_start = slice
            .find(cmd_marker)
            .expect("tauriInvoke missing in TYPED_SEND_COMMANDS")
            + cmd_marker.len();
        let cmd_end = slice[cmd_start..].find('"').expect("closing quote missing") + cmd_start;
        let cmd_name = &slice[cmd_start..cmd_end];
        assert!(
            commands_rs.contains(&format!("fn {}(", cmd_name)),
            "Commande typée send manquante dans commands/ : {} (canal {})",
            cmd_name,
            ch
        );
        assert!(
            main_rs.contains(&format!("commands::{}", cmd_name)),
            "Commande typée send non enregistrée dans main.rs : {} (canal {})",
            cmd_name,
            ch
        );
    }
}

#[test]
fn test_strict_csp_and_zero_inline_styles_frontend() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tauri_conf =
        std::fs::read_to_string(manifest_dir.join("tauri.conf.json")).expect("tauri.conf.json");
    assert!(tauri_conf.contains("style-src 'self'"));
    assert!(!tauri_conf.contains("'unsafe-inline'"));

    let index_html = std::fs::read_to_string(manifest_dir.join("../frontend/index.html"))
        .expect("frontend/index.html");
    assert!(!index_html.contains("'unsafe-inline'"));
    assert!(!index_html.contains("style=\""));

    fn check_no_csstext(dir: &Path) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                check_no_csstext(&p);
            } else if p.extension().and_then(|e| e.to_str()) == Some("js")
                && p.file_name().and_then(|n| n.to_str()) != Some("skinview3d.bundle.min.js")
            {
                let txt = std::fs::read_to_string(&p).unwrap();
                assert!(
                    !txt.contains("cssText"),
                    "style.cssText interdit sous CSP stricte dans {}",
                    p.display()
                );
            }
        }
    }
    check_no_csstext(&manifest_dir.join("../frontend/src"));
}

#[test]
fn test_cross_os_chromium_safe_storage_decryption() {
    let payload = r#"{"accounts":[{"name":"Steve","token":"secret-123"}]}"#;

    // 1. macOS Chromium os_crypt v10 (PBKDF2-HMAC-SHA1 1003 iterations)
    let mac_blob = crypto::aes128_encrypt_cbc_for_test(
        payload.as_bytes(),
        b"MacKeychainPassword!",
        1003,
        b"v10",
    );
    let dec_mac =
        crypto::decrypt_chromium_os_crypt_aes128_cbc(&mac_blob, b"MacKeychainPassword!", 1003)
            .expect("macOS v10 decrypt");
    assert_eq!(dec_mac, payload);

    // 2. Linux Chromium os_crypt v10 (hardcoded "peanuts", 1 iteration)
    let lin_v10 = crypto::aes128_encrypt_cbc_for_test(payload.as_bytes(), b"peanuts", 1, b"v10");
    let dec_v10 = crypto::decrypt_chromium_os_crypt_aes128_cbc(&lin_v10, b"peanuts", 1)
        .expect("Linux v10 decrypt");
    assert_eq!(dec_v10, payload);

    // 3. Linux Chromium os_crypt v11 (GNOME Keyring / KWallet secret, 1 iteration)
    let lin_v11 =
        crypto::aes128_encrypt_cbc_for_test(payload.as_bytes(), b"GnomeSecretKey99", 1, b"v11");
    let dec_v11 = crypto::decrypt_chromium_os_crypt_aes128_cbc(&lin_v11, b"GnomeSecretKey99", 1)
        .expect("Linux v11 decrypt");
    assert_eq!(dec_v11, payload);

    // 4. Wrong password or invalid prefix must fail cleanly
    assert!(crypto::decrypt_chromium_os_crypt_aes128_cbc(&mac_blob, b"WrongPass", 1003).is_err());
    assert!(
        crypto::decrypt_chromium_os_crypt_aes128_cbc(b"v990123456789abcdef", b"peanuts", 1)
            .is_err()
    );
}

#[test]
fn test_cross_os_updater_manifest_selection() {
    // macOS manifest: path points to .zip (for Electron Squirrel.Mac), files contains both .zip and .dmg
    let mac_yml = "\
version: 2.1.0
files:
  - url: Gens-Launcher_2.1.0_arm64.app.zip
    sha512: zipArmSha512==
    size: 12000000
  - url: Gens-Launcher_2.1.0_arm64.dmg
    sha512: dmgArmSha512==
    size: 13000000
  - url: Gens-Launcher_2.1.0_x64.dmg
    sha512: dmgX64Sha512==
    size: 13500000
path: Gens-Launcher_2.1.0_arm64.app.zip
sha512: zipArmSha512==
releaseDate: '2026-11-27T20:00:00.000Z'
";
    let mac_arm = updater::parse_electron_yml_for_target(mac_yml, "macos", "aarch64").unwrap();
    assert_eq!(mac_arm.path, "Gens-Launcher_2.1.0_arm64.dmg");
    assert_eq!(mac_arm.sha512, "dmgArmSha512==");
    assert_eq!(mac_arm.size, 13000000);

    let mac_x64 = updater::parse_electron_yml_for_target(mac_yml, "macos", "x86_64").unwrap();
    assert_eq!(mac_x64.path, "Gens-Launcher_2.1.0_x64.dmg");
    assert_eq!(mac_x64.sha512, "dmgX64Sha512==");

    // Linux multi-arch AppImage manifest
    let linux_yml = "\
version: 2.1.0
files:
  - url: Gens-Launcher_2.1.0_x86_64.AppImage
    sha512: linX64Sha==
    size: 14000000
  - url: Gens-Launcher_2.1.0_arm64.AppImage
    sha512: linArmSha==
    size: 13800000
path: Gens-Launcher_2.1.0_x86_64.AppImage
sha512: linX64Sha==
";
    let lin_x64 = updater::parse_electron_yml_for_target(linux_yml, "linux", "x86_64").unwrap();
    assert_eq!(lin_x64.path, "Gens-Launcher_2.1.0_x86_64.AppImage");
    assert_eq!(lin_x64.sha512, "linX64Sha==");

    let lin_arm = updater::parse_electron_yml_for_target(linux_yml, "linux", "aarch64").unwrap();
    assert_eq!(lin_arm.path, "Gens-Launcher_2.1.0_arm64.AppImage");
    assert_eq!(lin_arm.sha512, "linArmSha==");
}

#[test]
fn test_release_workflow_cross_os_invariants() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let release_yml =
        std::fs::read_to_string(manifest_dir.join("../.github/workflows/release.yml"))
            .expect("release.yml missing");
    // Space-free asset names uploaded for all 3 OSes (including macOS Universal Apple Silicon + Intel)
    assert!(release_yml.contains("Gens-Launcher_${version}_x64-setup.exe"));
    assert!(release_yml.contains("Gens-Launcher_${VERSION}_x86_64.AppImage"));
    assert!(release_yml.contains("--target universal-apple-darwin"));
    assert!(release_yml.contains("Gens-Launcher_${VERSION}_universal.app.zip"));
    assert!(release_yml.contains("Gens-Launcher_${VERSION}_universal.dmg"));
    // Squirrel.Mac ZIP + Rust DMG in latest-mac.yml
    assert!(release_yml.contains("ditto -c -k --sequesterRsrc --keepParent"));
    assert!(release_yml.contains("UTF8Encoding($false)"));

    // Verify universal macOS manifest matches both aarch64 and x86_64
    let univ_mac_yml = "\
version: 2.0.0
files:
  - url: Gens-Launcher_2.0.0_universal.app.zip
    sha512: univZipSha==
    size: 20000000
  - url: Gens-Launcher_2.0.0_universal.dmg
    sha512: univDmgSha==
    size: 21000000
path: Gens-Launcher_2.0.0_universal.app.zip
sha512: univZipSha==
";
    assert_eq!(
        updater::parse_electron_yml_for_target(univ_mac_yml, "macos", "aarch64")
            .unwrap()
            .path,
        "Gens-Launcher_2.0.0_universal.dmg"
    );
    assert_eq!(
        updater::parse_electron_yml_for_target(univ_mac_yml, "macos", "x86_64")
            .unwrap()
            .path,
        "Gens-Launcher_2.0.0_universal.dmg"
    );

    let hooks = std::fs::read_to_string(manifest_dir.join("nsis/hooks.nsh"))
        .expect("nsis/hooks.nsh missing");
    assert!(hooks.contains("Uninstall Gens Launcher.exe"));
    assert!(hooks.contains("com.gens.launcher"));
}

#[test]
fn test_node_rust_parity_fixes() {
    // 1. MOTD nested <span> balancing (§a§lText§r)
    let html = ping::parse_motd_html(&json!("§a§lBoldGreen§rNormal"));
    assert_eq!(
        html.matches("<span").count(),
        html.matches("</span>").count()
    );
    assert_eq!(html.matches("</span>").count(), 2);

    // 2. Classpath library deduplication key (group:artifact[:classifier])
    assert_eq!(
        game::lib_coord_key("org.ow2.asm:asm:9.6"),
        Some("org.ow2.asm:asm".into())
    );
    assert_eq!(
        game::lib_coord_key("org.lwjgl:lwjgl:3.3.3:natives-windows"),
        Some("org.lwjgl:lwjgl:natives-windows".into())
    );

    // 3. Log secret redaction for CLI flags (--accessToken, --session, --proxyPass)
    let redacted = game::redact_secret(
        "Launching --accessToken mySecretTok123 --proxyPass p@ss42 --username Steve",
        None,
    );
    assert!(!redacted.contains("mySecretTok123"));
    assert!(!redacted.contains("p@ss42"));
    assert!(redacted.contains("Steve"));

    // 4. fs:writeFile / fs:appendFile encodings + horizon::disconnect_horizon
    with_temp_sandbox(|root| {
        let p = root.join("enc_test.bin");
        let ps = p.to_string_lossy().to_string();
        assert_eq!(
            fs_ops::handle_fs("fs:writeFile", &json!([ps, "48656c6c6f", "hex"]))
                .get("ok")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            fs_ops::handle_fs("fs:appendFile", &json!([ps, "IFdvcmxk", "base64"]))
                .get("ok")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Hello World");

        let auth_dir = root.join("Horizon").join("auth");
        std::fs::create_dir_all(&auth_dir).unwrap();
        let tok = auth_dir.join("token_dropbox.json");
        std::fs::write(&tok, b"{}").unwrap();
        let res = crate::horizon::disconnect_horizon(Some("dropbox"));
        assert_eq!(res.get("success").and_then(|v| v.as_bool()), Some(true));
        assert!(!tok.exists());
    });
}

#[test]
fn test_full_parity_security_log4j_srv_discord_and_trusted_domains() {
    // 1. Log4Shell XML mitigation spec (1:1 with Node launcher.js:115-140)
    let (name_18, url_18, sha_18) = game::log4j_mitigation_spec(1, 8, 9).expect("MC 1.8.9 XML");
    assert_eq!(name_18, "log4j2_17-111.xml");
    assert!(url_18.starts_with("https://launcher.mojang.com/"));
    assert_eq!(sha_18, "dd2b723346a8dcd48e7f4d245f6bf09e98db9696");

    let (name_116, _, sha_116) = game::log4j_mitigation_spec(1, 16, 5).expect("MC 1.16.5 XML");
    assert_eq!(name_116, "log4j2_112-116.xml");
    assert_eq!(sha_116, "02937d122c86ce73319ef9975b58896fc1b491d1");

    assert!(game::log4j_mitigation_spec(1, 17, 1).is_none());
    assert!(game::log4j_mitigation_spec(1, 21, 4).is_none());
    assert!(game::log4j_mitigation_spec(26, 1, 0).is_none());

    // 2. RFC 2782 SRV priority/weight sorting
    let mut dns_pkt: Vec<u8> = vec![
        0x47, 0x4c, 0x81, 0x80, // ID=0x474c, standard response
        0x00, 0x00, // QDCOUNT=0
        0x00, 0x03, // ANCOUNT=3
        0x00, 0x00, 0x00, 0x00,
    ];
    let mut push_srv = |prio: u16, weight: u16, port: u16, target: &str| {
        dns_pkt.push(0x00); // root owner name
        dns_pkt.extend_from_slice(&[0x00, 0x21, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c]); // SRV IN TTL=60
        let mut rdata = Vec::new();
        rdata.extend_from_slice(&prio.to_be_bytes());
        rdata.extend_from_slice(&weight.to_be_bytes());
        rdata.extend_from_slice(&port.to_be_bytes());
        for lbl in target.split('.') {
            rdata.push(lbl.len() as u8);
            rdata.extend_from_slice(lbl.as_bytes());
        }
        rdata.push(0x00);
        dns_pkt.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        dns_pkt.extend_from_slice(&rdata);
    };
    push_srv(20, 100, 25566, "backup.example.net");
    push_srv(10, 5, 25567, "lowweight.example.net");
    push_srv(10, 50, 25568, "best.example.net");
    assert_eq!(
        ping::parse_srv_response(&dns_pkt),
        Some(("best.example.net".to_string(), 25568))
    );

    // 3. Discord incoming frame classification (PING -> PONG, CLOSE -> Close)
    assert_eq!(
        crate::discord::classify_incoming_frame(3, json!({ "nonce": "1" })),
        crate::discord::IncomingFrameAction::Pong(json!({ "nonce": "1" }))
    );
    assert_eq!(
        crate::discord::classify_incoming_frame(2, json!({})),
        crate::discord::IncomingFrameAction::Close
    );
    assert_eq!(
        crate::discord::classify_incoming_frame(1, json!({})),
        crate::discord::IncomingFrameAction::Ignore
    );

    // 4. Approved copy source provenance guard + trusted external domain persistence
    with_temp_sandbox(|root| {
        let ext_dir = std::env::temp_dir().join(format!("gens_ext_src_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&ext_dir);
        let ext_png = ext_dir.join("external_icon.png");
        std::fs::write(&ext_png, b"\x89PNG\r\n\x1a\nfakebody").unwrap();
        let ext_str = ext_png.to_string_lossy().to_string();

        // Unapproved external file must be rejected
        assert!(!network::is_approved_copy_source(&ext_str));
        let denied = network::save_temp_copy(&ext_str, "icon.png", "icons", true);
        assert!(denied.is_err());

        // After native picker approval, copy succeeds
        network::approve_copy_source(&ext_str);
        assert!(network::is_approved_copy_source(&ext_str));
        let ok_res = network::save_temp_copy(&ext_str, "icon.png", "icons", true);
        assert!(ok_res.is_ok());

        // File already inside sandbox is implicitly approved
        let inside_png = root.join("local_icon.png");
        std::fs::write(&inside_png, b"\x89PNG\r\n\x1a\nfakebody").unwrap();
        assert!(network::is_approved_copy_source(
            &inside_png.to_string_lossy()
        ));

        let _ = std::fs::remove_dir_all(&ext_dir);

        // Trusted external domain persistence
        assert!(!crate::system::is_trusted_external_host(
            "custom-modsite.example"
        ));
        crate::system::remember_trusted_external_host("Custom-ModSite.Example").unwrap();
        assert!(crate::system::is_trusted_external_host(
            "custom-modsite.example"
        ));
    });
}

#[test]
fn test_100_percent_parity_asset_scope_logj4_aes_cbc_and_icon_ext() {
    // 1. tauri.conf.json assetProtocol.scope must use $CONFIG/GensLauncher/** and deny both Horizon/** & horizon/**
    let tauri_conf: Value = serde_json::from_str(include_str!("../../tauri.conf.json"))
        .expect("tauri.conf.json valid JSON");
    let allow = tauri_conf
        .pointer("/app/security/assetProtocol/scope/allow")
        .and_then(|v| v.as_array())
        .expect("assetProtocol.scope.allow");
    let deny = tauri_conf
        .pointer("/app/security/assetProtocol/scope/deny")
        .and_then(|v| v.as_array())
        .expect("assetProtocol.scope.deny");
    assert!(
        allow
            .iter()
            .any(|v| v.as_str() == Some("$CONFIG/GensLauncher/**"))
    );
    assert!(
        !allow
            .iter()
            .any(|v| v.as_str() == Some("$APPDATA/GensLauncher/**"))
    );
    assert!(
        deny.iter()
            .any(|v| v.as_str() == Some("$CONFIG/GensLauncher/Horizon/**"))
    );
    assert!(
        deny.iter()
            .any(|v| v.as_str() == Some("$CONFIG/GensLauncher/horizon/**"))
    );

    with_temp_sandbox(|root| {
        // 2. Legacy MCLC typo override `logj4ConfigurationFile` must be sandbox-validated
        let bad_logj4 = json!({
            "overrides": {
                "logj4ConfigurationFile": root.join("..").join("outside.xml").to_string_lossy()
            }
        });
        assert!(game_validation::validate_launch_overrides(&bad_logj4).is_err());
        let ok_logj4 = json!({
            "overrides": {
                "logj4ConfigurationFile": root.join("instances").join("test").join("log4j2.xml").to_string_lossy()
            }
        });
        assert!(game_validation::validate_launch_overrides(&ok_logj4).is_ok());

        // 3. Legacy Node `aes:` (AES-256-CBC) decryption + automatic migration in read_secure_json
        let sample = "{\"accounts\":[{\"name\":\"Steve\"}]}";
        let legacy_pbkdf2 = crypto::encrypt_legacy_aes256_cbc_for_test(sample, false);
        assert_eq!(crypto::decrypt_string(&legacy_pbkdf2).unwrap(), sample);

        let legacy_sha256 = crypto::encrypt_legacy_aes256_cbc_for_test(sample, true);
        assert_eq!(crypto::decrypt_string(&legacy_sha256).unwrap(), sample);

        let acc_path = root.join("accounts.json");
        std::fs::write(&acc_path, &legacy_pbkdf2).unwrap();
        let read_val = crypto::read_secure_json(&acc_path.to_string_lossy()).unwrap();
        assert_eq!(
            read_val
                .pointer("/accounts/0/name")
                .and_then(|v| v.as_str()),
            Some("Steve")
        );
        // Must have been migrated away from `aes:` on disk
        let migrated_raw = std::fs::read_to_string(&acc_path).unwrap();
        assert!(!migrated_raw.starts_with("aes:"));

        // 4. copy-image-to-sandbox with extensionless destName ("icon") preserves/infers `.png`
        let src_png = root.join("source_avatar.png");
        std::fs::write(&src_png, b"\x89PNG\r\n\x1a\nfakebody").unwrap();
        let res =
            network::save_temp_copy(&src_png.to_string_lossy(), "icon", "icons", true).unwrap();
        let dest_str = res.get("destPath").and_then(|v| v.as_str()).unwrap_or("");
        assert!(
            dest_str.ends_with("icon.png"),
            "Expected icon.png, got: {}",
            dest_str
        );

        let png_b64 = encoding::base64_encode(b"\x89PNG\r\n\x1a\nfakebody");
        let res_b64 = network::save_uploaded_bytes(&png_b64, "icon", "icons", true).unwrap();
        let dest_b64 = res_b64
            .get("destPath")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(
            dest_b64.ends_with("icon.png"),
            "Expected icon.png, got: {}",
            dest_b64
        );
    });
}

#[test]
fn test_remaining_node_parity_gaps() {
    // 1. Arch regex matching in eval_rules_full
    let features = std::collections::HashSet::new();
    let rule_alt = json!([{ "action": "allow", "os": { "arch": "x86|amd64|x86_64" } }]);
    assert!(game::eval_rules_full(
        Some(&rule_alt),
        "windows",
        "x86_64",
        &features
    ));
    assert!(!game::eval_rules_full(
        Some(&rule_alt),
        "windows",
        "arm64",
        &features
    ));

    let rule_invalid = json!([{ "action": "allow", "os": { "arch": "x86;rm -rf" } }]);
    assert!(!game::eval_rules_full(
        Some(&rule_invalid),
        "windows",
        "x86",
        &features
    ));

    // 2. Horizon >= 1.4.3 version guard
    assert!(!crate::horizon::is_version_at_least("1.4.2", "1.4.3"));
    assert!(crate::horizon::is_version_at_least("v1.4.3", "1.4.3"));
    assert!(crate::horizon::is_version_at_least("1.5.0", "1.4.3"));

    // 3. run_forge_installer restricts installerPath to installers/ and rootPath to instances/
    with_temp_sandbox(|dir| {
        let inst_dir = dir.join("instances").join("my_inst");
        let installers_dir = dir.join("installers");
        std::fs::create_dir_all(&inst_dir).unwrap();
        std::fs::create_dir_all(&installers_dir).unwrap();
        let outside_jar = dir.join("evil.jar");
        std::fs::write(&outside_jar, b"PK\x03\x04").unwrap();
        let fake_java = dir.join(if cfg!(windows) { "java.exe" } else { "java" });
        std::fs::write(&fake_java, b"fake").unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let res = rt.block_on(game::run_forge_installer(
            &fake_java.to_string_lossy(),
            &outside_jar.to_string_lossy(),
            &inst_dir.to_string_lossy(),
        ));
        assert!(
            res.is_err(),
            "Expected outside installerPath to be rejected"
        );

        let valid_jar = installers_dir.join("forge-installer.jar");
        std::fs::write(&valid_jar, b"PK\x03\x04").unwrap();
        let res_root = rt.block_on(game::run_forge_installer(
            &fake_java.to_string_lossy(),
            &valid_jar.to_string_lossy(),
            &dir.join("other").to_string_lossy(),
        ));
        assert!(
            res_root.is_err(),
            "Expected non-instances rootPath to be rejected"
        );
    });
}
