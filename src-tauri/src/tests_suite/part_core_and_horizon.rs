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
fn test_hex_and_base64_roundtrip() {
    let data = b"Gens Launcher Rust 2026!";
    assert_eq!(
        encoding::hex_decode(&encoding::hex_encode(data)).unwrap(),
        data
    );
    assert_eq!(
        encoding::base64_decode(&encoding::base64_encode(data)).unwrap(),
        data
    );
}

#[test]
fn test_ssrf_blocks_private_ips() {
    assert!(ping::is_private_or_reserved_ip(
        "127.0.0.1".parse::<IpAddr>().unwrap()
    ));
    assert!(ping::is_private_or_reserved_ip(
        "10.0.0.5".parse::<IpAddr>().unwrap()
    ));
    assert!(ping::is_private_or_reserved_ip(
        "192.168.1.1".parse::<IpAddr>().unwrap()
    ));
    assert!(ping::is_private_or_reserved_ip(
        "169.254.169.254".parse::<IpAddr>().unwrap()
    ));
    assert!(!ping::is_private_or_reserved_ip(
        "8.8.8.8".parse::<IpAddr>().unwrap()
    ));
}

#[test]
fn test_sandbox_rejects_escape_unc_and_renderer_secrets() {
    with_temp_sandbox(|root| {
        let inside = root.join("instances").join("test");
        assert!(sandbox::assert_write_sandbox(&inside.to_string_lossy()).is_ok());

        let escape = root.join("..").join("evil.txt");
        assert!(sandbox::assert_write_sandbox(&escape.to_string_lossy()).is_err());

        assert!(sandbox::assert_write_sandbox(r"\\evil-server\share\file.txt").is_err());
        assert!(sandbox::assert_write_sandbox(r"/\evil-server/share/file.txt").is_err());

        let secret = root.join(".secret_key");
        assert!(sandbox::assert_renderer_path_allowed(&secret, sandbox::AccessMode::Read).is_err());
        let msa = root.join("msa-cache").join("gens-1.json");
        assert!(sandbox::assert_renderer_path_allowed(&msa, sandbox::AccessMode::Read).is_err());
        let java_write = root.join("java").join("jre21").join("evil.dll");
        assert!(
            sandbox::assert_renderer_path_allowed(&java_write, sandbox::AccessMode::Write).is_err()
        );
        assert!(sandbox::assert_renderer_path_allowed(root, sandbox::AccessMode::Delete).is_err());
    });
}

#[test]
fn test_game_validation_blocks_dangerous_jvm_and_overrides() {
    with_temp_sandbox(|root| {
        assert!(game_validation::validate_custom_jvm_args(Some(&json!(["-XX:+UseG1GC"]))).is_ok());
        assert!(
            game_validation::validate_custom_jvm_args(Some(&json!(["-javaagent:evil.jar"])))
                .is_err()
        );
        assert!(game_validation::validate_custom_jvm_args(Some(&json!(["-jar"]))).is_err());
        assert!(
            game_validation::validate_custom_jvm_args(Some(&json!(["--module-path=/tmp"])))
                .is_err()
        );
        assert!(game_validation::validate_custom_jvm_args(Some(&json!(["@argfile.txt"]))).is_err());
        assert!(
            game_validation::validate_custom_launch_args(Some(&json!(["--accessToken=stolen"])))
                .is_err()
        );
        assert!(game_validation::validate_safe_segment("../1.20", "version").is_err());
        assert!(game_validation::validate_safe_segment("1.21.4", "version").is_ok());

        let bad_opts = json!({ "overrides": { "gameDirectory": root.join("..").join("outside").to_string_lossy() } });
        assert!(game_validation::validate_launch_overrides(&bad_opts).is_err());

        let bad_url =
            json!({ "overrides": { "url": { "meta": "http://piston-meta.mojang.com/x" } } });
        assert!(game_validation::validate_launch_overrides(&bad_url).is_err());

        assert!(system::is_blocked_executable_path(&root.join("evil.exe")));
        assert!(system::is_blocked_executable_path(&root.join("run.bat")));
        assert!(!system::is_blocked_executable_path(
            &root.join("latest.log")
        ));
    });
}

#[test]
fn test_crypto_roundtrip() {
    with_temp_sandbox(|root| {
        let enc = crypto::encrypt_string("{\"list\":[]}").unwrap();
        let dec = crypto::decrypt_string(&enc).unwrap();
        assert_eq!(dec, "{\"list\":[]}");
        assert_eq!(
            crypto::hash_bytes(b"abc", "md5").unwrap(),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert_eq!(
            crypto::hash_bytes(b"abc", "sha1").unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            crypto::hash_bytes(b"abc", "sha256").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let big_data: Vec<u8> = (0..150_000usize)
            .map(|i| ((i * 31 + 7) % 256) as u8)
            .collect();
        let big_path = root.join("stream_hash_test.bin");
        std::fs::write(&big_path, &big_data).unwrap();
        for algo in ["md5", "sha1", "sha256", "sha512"] {
            assert_eq!(
                crypto::hash_file(&big_path, algo).unwrap(),
                crypto::hash_bytes(&big_data, algo).unwrap()
            );
        }
    });
}

#[test]
fn test_motd_single_line_css_classes() {
    let comp = json!({ "text": "§aHypixel\n§c[1.8]" });
    let html = ping::parse_motd_html(&comp);
    assert!(html.contains("mc-c-green"));
    assert!(html.contains("mc-c-red"));
    assert!(!html.contains("<br>"));
    assert!(!html.contains("style="));
}

#[test]
fn test_horizon_and_java_schemas() {
    with_temp_sandbox(|_| {
        let h = horizon::check_horizon_status();
        assert!(h.get("installed").is_some());
        assert!(h.get("localVersion").is_some());
        assert!(h.get("linked").is_some());
        assert!(h.get("provider").is_some());

        let j = game::scan_java_versions();
        assert_eq!(j.get("success").and_then(|v| v.as_bool()), Some(true));
        assert!(j.get("paths").and_then(|v| v.as_array()).is_some());
    });
}

#[test]
fn test_fs_ops_and_zip_roundtrip() {
    with_temp_sandbox(|root| {
        let sub = root.join("_rust_test_tmp");
        let file_p = sub.join("hello.txt");
        let w = fs_ops::handle_fs(
            "fs:writeFile",
            &json!([file_p.to_string_lossy(), "bonjour", "utf8"]),
        );
        assert_eq!(w.get("ok").and_then(|v| v.as_bool()), Some(true));

        let r = fs_ops::handle_fs("fs:readFile", &json!([file_p.to_string_lossy(), "utf8"]));
        assert_eq!(r.get("data").and_then(|v| v.as_str()), Some("bonjour"));

        let zip_p = root.join("_rust_test_tmp.zip");
        let c =
            archive::compress_folder(None, &sub.to_string_lossy(), &zip_p.to_string_lossy(), &[])
                .unwrap();
        assert_eq!(c.get("success").and_then(|v| v.as_bool()), Some(true));

        assert!(
            archive::compress_folder(None, &root.to_string_lossy(), &zip_p.to_string_lossy(), &[])
                .is_err()
        );

        let rz = archive::read_zip_text(&zip_p.to_string_lossy(), &["hello.txt".into()]).unwrap();
        assert_eq!(rz.get("text").and_then(|v| v.as_str()), Some("bonjour"));
    });
}

#[test]
fn test_nbt_parser_basic_compound() {
    let mut buf = vec![10, 0, 0, 8, 0, 4];
    buf.extend_from_slice(b"name");
    buf.extend_from_slice(&[0, 7]);
    buf.extend_from_slice(b"Hypixel");
    buf.push(0);
    let parsed = nbt::parse_nbt(&buf).unwrap();
    assert_eq!(
        parsed.pointer("/value/name/value").and_then(|v| v.as_str()),
        Some("Hypixel")
    );

    let bad = vec![10, 0, 0, 7, 0, 1, b'x', 0x7f, 0xff, 0xff, 0xff];
    assert!(nbt::parse_nbt(&bad).is_err());
}

#[test]
fn test_mc_version_parsing_arch_rules_and_semver() {
    assert_eq!(game::parse_mc_version("26.1-forge-62.1.0"), (26, 1, 0));
    assert_eq!(
        game::parse_mc_version("fabric-loader-0.16.0-1.21.4"),
        (1, 21, 4)
    );
    assert_eq!(game::parse_mc_version("26w01a"), (26, 0, 0));
    assert_eq!(game::parse_mc_version("14w10a"), (1, 0, 0));

    assert!(game::is_modern_forge(
        &json!({ "id": "26.1-forge-62.1.0", "inheritsFrom": "26.1" })
    ));
    assert!(game::is_modern_forge(
        &json!({ "id": "neoforge-21.1.0", "inheritsFrom": "1.21.1" })
    ));
    assert!(!game::is_modern_forge(
        &json!({ "id": "1.12.2-forge", "inheritsFrom": "1.12.2" })
    ));

    assert!(game::should_skip_lib(
        &json!({ "name": "org.lwjgl:lwjgl:3.3.3:natives-linux" }),
        "linux",
        "arm64"
    ));
    assert!(!game::should_skip_lib(
        &json!({ "name": "org.lwjgl:lwjgl:3.3.3:natives-linux-arm64" }),
        "linux",
        "arm64"
    ));
    assert!(game::should_skip_lib(
        &json!({ "name": "foo:bar:1.0", "rules": [{ "action": "allow", "os": { "arch": "^x86$" } }] }),
        "windows",
        "x86_64"
    ));

    assert!(!horizon::is_semver_newer("v1.4.0", "v1.5.0"));
    assert!(horizon::is_semver_newer("v1.5.1", "v1.5.0"));
    assert!(!horizon::is_semver_newer("1.9.4", "v1.9.4"));
}

#[test]
fn test_domain_allowlist_and_shortcut_sanitization() {
    assert!(game_validation::is_allowed_domain(
        "cdn.modrinth.com",
        game_validation::ALLOWED_DOWNLOAD_DOMAINS
    ));
    assert!(!game_validation::is_allowed_domain(
        "evil-modrinth.com",
        game_validation::ALLOWED_DOWNLOAD_DOMAINS
    ));
    assert!(game_validation::is_allowed_domain(
        "objects.githubusercontent.com",
        game_validation::MULTI_TENANT_DOMAINS
    ));
    assert_eq!(system::sanitize_shortcut_name("CON"), "");
    assert_eq!(
        system::sanitize_shortcut_name("My Instance; rm -rf /"),
        "My Instance rm -rf"
    );
}

#[test]
fn test_parse_electron_yml_manifest() {
    let yml = "\
version: 2.0.0
files:
  - url: Gens-Launcher_2.0.0_x64-setup.exe
    sha512: abcdef123456==
    size: 11400000
path: Gens-Launcher_2.0.0_x64-setup.exe
sha512: abcdef123456==
releaseDate: '2026-11-27T15:00:00.000Z'
";
    let info = updater::parse_electron_yml(yml).unwrap();
    assert_eq!(info.version, "2.0.0");
    assert_eq!(info.path, "Gens-Launcher_2.0.0_x64-setup.exe");
    assert_eq!(info.sha512, "abcdef123456==");
    assert_eq!(info.size, 11400000);
}

#[test]
fn test_horizon_args_whitelist_and_settings_merge() {
    assert!(
        horizon::validate_horizon_args(&["--sync".into(), "Survival 1.21".into()], false).is_ok()
    );
    assert!(horizon::validate_horizon_args(&["--check".into(), "--dry-run".into()], false).is_ok());
    assert!(horizon::validate_horizon_args(&["--logout".into()], false).is_err());
    assert!(horizon::validate_horizon_args(&["--logout".into()], true).is_ok());
    assert!(horizon::validate_horizon_args(&["--sync".into(), "../evil".into()], false).is_err());
    assert!(horizon::validate_horizon_args(&["--sync".into(), "a;rm -rf".into()], false).is_err());
    assert!(horizon::validate_horizon_args(&["--evil-cmd".into()], true).is_err());

    with_temp_sandbox(|_| {
        horizon::save_horizon_settings(&json!({
            "provider": "dropbox",
            "syncMode": "SMART",
            "deltaThreshold": 12,
            "e2eEncryption": true,
            "selectiveProfiles": { "Survival": "ESSENTIAL", "Bad": "INVALID" }
        }))
        .unwrap();
        horizon::save_horizon_settings(&json!({ "autoSync": false })).unwrap();
        let s = horizon::get_horizon_settings();
        assert_eq!(s.get("provider").and_then(|v| v.as_str()), Some("dropbox"));
        assert_eq!(
            s.get("deltaCleanupThreshold").and_then(|v| v.as_i64()),
            Some(12)
        );
        assert_eq!(s.get("e2eEncryption").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(s.get("autoSync").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(
            s.pointer("/selectiveProfiles/Survival")
                .and_then(|v| v.as_str()),
            Some("ESSENTIAL")
        );
        assert!(s.pointer("/selectiveProfiles/Bad").is_none());

        assert!(horizon::save_horizon_settings(&json!({ "provider": "evil" })).is_err());
        assert!(horizon::save_horizon_settings(&json!({ "deltaCleanupThreshold": 999 })).is_err());
    });
}

#[test]
fn test_magic_bytes_and_sandbox_upload_guards() {
    assert!(network::is_valid_image_magic(b"\x89PNG\r\n\x1a\nrest"));
    assert!(network::is_valid_image_magic(b"\xFF\xD8\xFF\xE0"));
    assert!(!network::is_valid_image_magic(b"MZ\x90\x00executable"));
    assert!(network::is_valid_zip_magic(b"PK\x03\x04content"));
    assert!(!network::is_valid_zip_magic(b"not a zip"));

    with_temp_sandbox(|_| {
        let png_b64 = encoding::base64_encode(b"\x89PNG\r\n\x1a\nfakebody");
        assert!(network::save_uploaded_bytes(&png_b64, "icon.png", "icons", true).is_ok());
        let exe_b64 = encoding::base64_encode(b"MZ\x90\x00notapng!");
        assert!(network::save_uploaded_bytes(&exe_b64, "evil.png", "icons", true).is_err());
        assert!(network::save_uploaded_bytes(&png_b64, "evil.exe", "icons", true).is_err());
        assert!(
            network::save_temp_copy(r"\\evil\share\icon.png", "icon.png", "icons", true).is_err()
        );
    });
}

#[test]
fn test_tar_gz_extraction_and_slip_protection() {
    use flate2::Compression;
    use flate2::write::GzEncoder;

    fn build_tar_gz(entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let mut tar_buf = Vec::new();
        for (name, typeflag, data) in entries {
            let mut hdr = [0u8; 512];
            hdr[..name.len()].copy_from_slice(name.as_bytes());
            hdr[100..108].copy_from_slice(b"0000755\0");
            let size_str = format!("{:011o}\0", data.len());
            hdr[124..136].copy_from_slice(size_str.as_bytes());
            hdr[156] = *typeflag;
            hdr[257..263].copy_from_slice(b"ustar\0");
            hdr[263..265].copy_from_slice(b"00");
            hdr[148..156].fill(b' ');
            let cksum: u32 = hdr.iter().map(|&b| b as u32).sum();
            let ck_str = format!("{:06o}\0 ", cksum);
            hdr[148..156].copy_from_slice(ck_str.as_bytes());
            tar_buf.extend_from_slice(&hdr);
            tar_buf.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar_buf.resize(tar_buf.len() + pad, 0);
        }
        tar_buf.resize(tar_buf.len() + 1024, 0);
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar_buf).unwrap();
        enc.finish().unwrap()
    }

    with_temp_sandbox(|root| {
        let good_tar = root.join("good.tar.gz");
        std::fs::write(
            &good_tar,
            build_tar_gz(&[("sub/hello.txt", b'0', b"salut")]),
        )
        .unwrap();
        let dst = root.join("tar_out");
        let res =
            archive::extract_tar(&good_tar.to_string_lossy(), &dst.to_string_lossy()).unwrap();
        assert_eq!(res.get("success").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            std::fs::read_to_string(dst.join("sub").join("hello.txt")).unwrap(),
            "salut"
        );

        let slip_tar = root.join("slip.tar.gz");
        std::fs::write(&slip_tar, build_tar_gz(&[("../escape.txt", b'0', b"bad")])).unwrap();
        assert!(archive::extract_tar(&slip_tar.to_string_lossy(), &dst.to_string_lossy()).is_err());

        let sym_tar = root.join("sym.tar.gz");
        std::fs::write(&sym_tar, build_tar_gz(&[("link", b'2', b"")])).unwrap();
        assert!(archive::extract_tar(&sym_tar.to_string_lossy(), &dst.to_string_lossy()).is_err());
    });
}

#[test]
fn test_folder_size_contract_and_duplicate_filter() {
    with_temp_sandbox(|root| {
        let src = root.join("inst_a");
        let dst = root.join("inst_b");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("options.txt"), b"fov:90").unwrap();
        std::fs::write(src.join("instance.lock"), b"12345").unwrap();
        std::fs::write(src.join("latest.log"), b"logdata").unwrap();
        std::fs::write(src.join("temp.tmp"), b"tmp").unwrap();

        let sz = system::get_folder_size_cmd(&src.to_string_lossy()).unwrap();
        assert_eq!(sz.get("success").and_then(|v| v.as_bool()), Some(true));
        assert!(sz.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) > 0);

        system::duplicate_instance_folder(&src.to_string_lossy(), &dst.to_string_lossy()).unwrap();
        assert!(dst.join("options.txt").is_file());
        assert!(!dst.join("instance.lock").exists());
        assert!(!dst.join("latest.log").exists());
        assert!(!dst.join("temp.tmp").exists());
    });
}

#[test]
fn test_diagnostic_log_redaction_and_open_path_whitelist() {
    let raw = "User C:\\Users\\Alice\\AppData Bearer secretTok123 --accessToken=myToken456 alice@example.com";
    let red = system::redact_diagnostic_log(raw, r"C:\Users\Alice", "Alice");
    assert!(red.contains("<USER_HOME>"));
    assert!(!red.contains("secretTok123"));
    assert!(!red.contains("myToken456"));
    assert!(!red.contains("alice@example.com"));
    assert!(red.contains("<EMAIL_REDACTED>"));

    assert!(!system::is_blocked_executable_path(Path::new("latest.log")));
    assert!(!system::is_blocked_executable_path(Path::new("icon.png")));
    assert!(system::is_blocked_executable_path(Path::new("evil.exe")));
    assert!(system::is_blocked_executable_path(Path::new("notes.docx")));
    assert!(system::is_blocked_executable_path(Path::new("log.txt:ads")));
    assert!(system::is_blocked_executable_path(Path::new("log.txt.")));
}

#[test]
fn test_auto_launch_percent_decoding() {
    let encoded = system::percent_encode_component("Mon Instance 1.21");
    assert_eq!(encoded, "Mon%20Instance%201.21");
    let args = vec!["gens.exe".into(), format!("--auto-launch={}", encoded)];
    assert_eq!(
        app_setup::parse_auto_launch_arg(&args).as_deref(),
        Some("Mon Instance 1.21")
    );
}

#[test]
fn test_trusted_external_domains() {
    with_temp_sandbox(|root| {
        assert!(system::is_trusted_external_host("github.com"));
        assert!(system::is_trusted_external_host("api.modrinth.com"));
        assert!(!system::is_trusted_external_host("evil-modrinth.com"));
        assert!(!system::is_trusted_external_host("random-site.example"));

        std::fs::write(
            root.join("trusted_external_domains.json"),
            r#"["custom-trusted.example"]"#,
        )
        .unwrap();
        assert!(system::is_trusted_external_host("custom-trusted.example"));
    });
}

#[test]
fn test_secure_json_allowlist_and_migration() {
    with_temp_sandbox(|root| {
        let accounts = root.join("accounts.json");
        let data = json!({ "accounts": [{ "name": "Steve" }] });
        crypto::write_secure_json(&accounts.to_string_lossy(), &data).unwrap();
        let raw = std::fs::read_to_string(&accounts).unwrap();
        assert!(
            !raw.starts_with('{'),
            "accounts.json must be encrypted on disk"
        );
        let read_back = crypto::read_secure_json(&accounts.to_string_lossy()).unwrap();
        assert_eq!(read_back, data);

        let cf = root.join("cf_api_key.enc");
        std::fs::write(&cf, r#"{"key":"abc123"}"#).unwrap();
        let migrated = crypto::read_secure_json(&cf.to_string_lossy()).unwrap();
        assert_eq!(migrated, json!({ "key": "abc123" }));
        let raw_after = std::fs::read_to_string(&cf).unwrap();
        assert!(
            !raw_after.starts_with('{'),
            "legacy plaintext must be re-encrypted"
        );

        let evil = root.join("evil.json");
        assert!(crypto::write_secure_json(&evil.to_string_lossy(), &data).is_err());
        assert!(crypto::read_secure_json(&evil.to_string_lossy()).is_err());
        let settings = root.join("settings.json");
        assert!(crypto::write_secure_json(&settings.to_string_lossy(), &data).is_err());
    });
}

#[test]
fn test_fs_ops_io_error_codes() {
    with_temp_sandbox(|root| {
        let missing = root.join("does_not_exist.txt");
        let res = fs_ops::handle_fs("fs:readFile", &json!([missing.to_string_lossy(), "utf8"]));
        assert_eq!(
            res.pointer("/error/code").and_then(|v| v.as_str()),
            Some("ENOENT")
        );

        let dir = root.join("a_dir");
        std::fs::create_dir_all(&dir).unwrap();
        let res_dir = fs_ops::handle_fs("fs:readFile", &json!([dir.to_string_lossy(), "utf8"]));
        assert_eq!(res_dir.get("ok").and_then(|v| v.as_bool()), Some(false));
        assert_ne!(
            res_dir.pointer("/error/code").and_then(|v| v.as_str()),
            Some("ENOENT"),
            "reading a directory must not report ENOENT"
        );
    });
}

#[test]
fn test_auto_backup_rotation_and_crash_log_collection() {
    with_temp_sandbox(|root| {
        let inst = root.join("instances").join("TestWorld");
        let world = inst.join("saves").join("MyWorld");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("level.dat"), b"world-bytes").unwrap();

        let backups = inst.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(
            backups.join("MyWorld_backup_auto_2020-01-01T00-00-00-000Z.zip"),
            b"old1",
        )
        .unwrap();
        std::fs::write(
            backups.join("MyWorld_backup_auto_2020-01-02T00-00-00-000Z.zip"),
            b"old2",
        )
        .unwrap();

        let res = archive::auto_backup_instance(None, &inst.to_string_lossy(), 2).unwrap();
        assert_eq!(res.get("success").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            res.get("created")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(1)
        );
        let remaining = std::fs::read_dir(&backups).unwrap().flatten().count();
        assert_eq!(
            remaining, 2,
            "backup rotation must keep only `limit` archives"
        );

        std::fs::create_dir_all(inst.join("crash-reports")).unwrap();
        std::fs::create_dir_all(inst.join("logs")).unwrap();
        std::fs::write(
            inst.join("crash-reports").join("crash-1.txt"),
            "OutOfMemoryError",
        )
        .unwrap();
        std::fs::write(inst.join("logs").join("latest.log"), "line1\nline2").unwrap();
        std::fs::write(
            inst.join("hs_err_pid1234.log"),
            "EXCEPTION_ACCESS_VIOLATION",
        )
        .unwrap();

        let logs = system::collect_crash_logs(&inst.to_string_lossy()).unwrap();
        assert_eq!(
            logs.get("latestReport").and_then(|v| v.as_str()),
            Some("OutOfMemoryError")
        );
        assert_eq!(
            logs.get("logData").and_then(|v| v.as_str()),
            Some("line1\nline2")
        );
        assert_eq!(
            logs.get("hsErrLog").and_then(|v| v.as_str()),
            Some("EXCEPTION_ACCESS_VIOLATION")
        );
        assert_eq!(logs.get("debugTail").and_then(|v| v.as_str()), Some(""));
    });
}

#[test]
fn test_main_log_pruning_and_horizon_legacy_migration() {
    with_temp_sandbox(|root| {
        let logs_dir = root.join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        for i in 1..=6 {
            std::fs::write(logs_dir.join(format!("main-process_{}.log", i)), "log").unwrap();
        }
        std::fs::write(logs_dir.join("other.log"), "keep").unwrap();
        system::prune_old_main_logs(&logs_dir, 4);
        let main_count = std::fs::read_dir(&logs_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("main-process_"))
            .count();
        assert_eq!(main_count, 4);
        assert!(logs_dir.join("other.log").exists());

        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("horizon_version.json"), r#"{"version":"1.5.0"}"#).unwrap();
        std::fs::write(bin.join("token_google.json"), "{}").unwrap();
        std::fs::write(bin.join("meta_survival.json"), "{}").unwrap();
        std::fs::write(bin.join("manifest_survival.json"), "{}").unwrap();
        std::fs::write(root.join("horizon_temp.txt"), "tmp").unwrap();

        horizon::migrate_legacy_bin();
        assert!(root.join("Horizon").join("horizon_version.json").is_file());
        assert!(
            root.join("Horizon")
                .join("auth")
                .join("token_google.json")
                .is_file()
        );
        assert!(
            root.join("Horizon")
                .join("metadata")
                .join("meta_survival.json")
                .is_file()
        );
        assert!(
            root.join("Horizon")
                .join("manifests")
                .join("manifest_survival.json")
                .is_file()
        );
        assert!(
            !bin.exists(),
            "legacy bin/ should be purged when Horizon >= 1.4.2"
        );
        assert!(!root.join("horizon_temp.txt").exists());
    });
}

#[test]
fn test_discord_activity_and_clear_payloads() {
    let clear = discord::build_activity_payload(&json!("clear"));
    assert_eq!(
        clear.pointer("/cmd").and_then(|v| v.as_str()),
        Some("SET_ACTIVITY")
    );
    assert!(clear.pointer("/args/activity").is_some_and(|v| v.is_null()));

    let full = discord::build_activity_payload(&json!({
        "details": "En jeu — Survival",
        "state": "Minecraft 1.21.4",
        "startTimestamp": 1700000000000u64,
        "largeImageKey": "mc_icon",
        "largeImageText": "Survival",
        "smallImageKey": "fabric",
        "smallImageText": "Fabric",
        "buttons": [{ "label": "Gens Launcher", "url": "https://example.com" }]
    }));
    assert_eq!(
        full.pointer("/args/activity/details")
            .and_then(|v| v.as_str()),
        Some("En jeu — Survival")
    );
    assert_eq!(
        full.pointer("/args/activity/timestamps/start")
            .and_then(|v| v.as_u64()),
        Some(1700000000)
    );
    assert_eq!(
        full.pointer("/args/activity/assets/small_image")
            .and_then(|v| v.as_str()),
        Some("fabric")
    );
    assert_eq!(
        full.pointer("/args/activity/buttons/0/label")
            .and_then(|v| v.as_str()),
        Some("Gens Launcher")
    );
}

#[test]
fn test_horizon_wire_contract_and_cli_parity() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ipc_ts = std::fs::read_to_string(manifest_dir.join("../frontend/src/types/ipc.ts"))
        .expect("frontend/src/types/ipc.ts missing");

    // Verify all Horizon stdout message types documented in types/ipc.ts
    for step in [
        "CHECKING",
        "DOWNLOADING",
        "VERIFYING",
        "EXTRACTING",
        "APPLYING_DELTA",
        "COMPRESSING",
        "UPLOADING",
    ] {
        assert!(
            ipc_ts.contains(&format!("\"{}\"", step)),
            "Missing Horizon step {}",
            step
        );
    }
    for err_code in ["ERR_ALREADY_RUNNING", "AUTH_EXPIRED", "NOT_ON_CLOUD"] {
        assert!(
            ipc_ts.contains(&format!("\"{}\"", err_code)),
            "Missing Horizon errorCode {}",
            err_code
        );
    }

    // Verify CLI command whitelist accepts all expected Horizon operations and rejects unsafe flags
    for cmd in [
        "--check",
        "--sync",
        "--upload",
        "--login",
        "--quota",
        "--rollback",
        "--status",
        "--clean",
        "--has-e2e-key",
        "--help",
        "--version",
    ] {
        assert!(
            horizon::validate_horizon_args(&[cmd.to_string()], false).is_ok(),
            "Public Horizon command {} should be allowed",
            cmd
        );
    }
    for internal in ["--logout", "--set-e2e-key", "--get-e2e-key"] {
        assert!(horizon::validate_horizon_args(&[internal.to_string()], false).is_err());
        assert!(horizon::validate_horizon_args(&[internal.to_string()], true).is_ok());
    }
    assert!(
        horizon::validate_horizon_args(
            &["--sync".into(), "--delete".into(), "Survie".into()],
            false
        )
        .is_ok()
    );
    assert!(horizon::validate_horizon_args(&["--sync".into(), "../escape".into()], false).is_err());
}

#[test]
fn test_native_process_pid_checks() {
    let self_pid = std::process::id();
    assert!(system::is_pid_alive(self_pid));
    assert!(!system::is_pid_alive(0));
    assert!(!system::is_pid_matching_names(
        0,
        &["java.exe", "javaw.exe"]
    ));
    assert!(!system::is_pid_matching_names(
        self_pid,
        &["definitely_not_this_binary.exe"]
    ));
}

#[test]
fn test_public_https_and_redirect_guards() {
    assert!(game_validation::assert_public_https_url("https://piston-meta.mojang.com/v1").is_ok());
    assert!(game_validation::assert_public_https_url("http://piston-meta.mojang.com/v1").is_err());
    assert!(game_validation::assert_public_https_url("https://127.0.0.1/file.jar").is_err());
    assert!(game_validation::assert_public_https_url("https://localhost/file.jar").is_err());
    assert!(game_validation::assert_public_https_url("https://user:pass@example.com/a").is_err());

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let disallowed = network::get_https_with_validated_redirects(
            "https://evil.example.com/payload.jar",
            Some(game_validation::ALLOWED_DOWNLOAD_DOMAINS),
            true,
            true,
        )
        .await;
        assert!(disallowed.is_err());

        let missing_hash = network::get_https_with_validated_redirects(
            "https://github.com/org/repo/releases/download/v1/mod.jar",
            Some(game_validation::ALLOWED_DOWNLOAD_DOMAINS),
            true,
            false,
        )
        .await;
        assert!(missing_hash.is_err());
    });
}

#[test]
fn test_phase1_security_and_unicode_redaction_guards() {
    with_temp_sandbox(|data_dir| {
        assert!(
            sandbox::assert_renderer_path_allowed(
                &data_dir.join("updates").join("setup.exe"),
                sandbox::AccessMode::Write
            )
            .is_err()
        );
        assert!(
            sandbox::assert_renderer_path_allowed(
                &data_dir.join("updates").join("setup.exe"),
                sandbox::AccessMode::Delete
            )
            .is_err()
        );
        assert!(
            sandbox::assert_renderer_path_allowed(
                &data_dir.join("bin").join("token_google.json"),
                sandbox::AccessMode::Read
            )
            .is_err()
        );
        assert!(
            sandbox::assert_renderer_path_allowed(
                &data_dir.join("bin").join(".machine_id"),
                sandbox::AccessMode::Read
            )
            .is_err()
        );
    });

    // Unicode characters whose lowercase expands/shrinks UTF-8 byte length must never panic
    let sample = "İstanbul C:\\Users\\Alice\\AppData\\Gens K Suspected mod: ExampleMod (1.0)";
    let redacted = system::redact_diagnostic_log(sample, "c:\\users\\alice", "ALICE");
    assert!(redacted.contains("<USER_HOME>"));
    assert!(!redacted.to_lowercase().contains("\\alice\\"));
}
