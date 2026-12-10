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

// ---------------------------------------------------------------------------
// 1. Network, Auth & Domain Guards
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_upload_mojang_skin_validation() {
    let client = network::build_http_client();

    // Missing / invalid bearer token
    let r = network::upload_mojang_skin(&client, &json!({ "accessToken": "", "skinData": "" }))
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::upload_mojang_skin(
        &client,
        &json!({ "accessToken": "tok\r\ninjected", "skinData": "" }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    // Non-PNG magic bytes rejected before any network call
    let fake_png = encoding::base64_encode(b"NOT_A_PNG_FILE_HEADER_123456");
    let r = network::upload_mojang_skin(
        &client,
        &json!({ "accessToken": "valid_token_abc", "skinData": fake_png, "variant": "classic" }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));
    assert!(
        r.get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("PNG")
    );

    // Oversized (> 2 MiB) rejected
    let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
    big.resize(2 * 1024 * 1024 + 16, 0);
    let big_b64 = encoding::base64_encode(&big);
    let r = network::upload_mojang_skin(
        &client,
        &json!({ "accessToken": "valid_token_abc", "skinData": big_b64 }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));
    assert!(
        r.get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("2 Mo")
    );
}

#[tokio::test]
async fn test_fetch_mojang_raw_skin_and_profile_reject_invalid_inputs() {
    let client = network::build_http_client();

    let r = network::fetch_mojang_raw_skin(&client, &json!({ "name": "../evil", "uuid": "" }))
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::fetch_mojang_raw_skin(
        &client,
        &json!({ "name": "waytoolongusername12345", "uuid": "" }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::fetch_mojang_raw_skin(&client, &json!({ "name": "", "uuid": "bad-uuid" }))
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::fetch_mojang_profile(&client, &json!({ "token": "", "uuid": "not-valid" }))
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));
}

#[tokio::test]
async fn test_search_modrinth_and_fetch_curseforge_domain_guards() {
    let client = network::build_http_client();

    let r = network::search_modrinth(&client, "https://evil-modrinth.com/v2/search")
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::search_modrinth(&client, "http://api.modrinth.com/v2/search")
        .await
        .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::fetch_curseforge(
        &client,
        &json!({ "url": "https://evil-curseforge.com/v1/mods", "apiKey": "k" }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));

    let r = network::fetch_curseforge(
        &client,
        &json!({ "url": "http://api.curseforge.com/v1/mods", "apiKey": "k" }),
    )
    .await
    .unwrap();
    assert_eq!(r.get("success").and_then(|v| v.as_bool()), Some(false));
}

#[test]
fn test_msa_cache_delete_and_https_download_guards() {
    // Reject traversal / invalid session labels
    assert_eq!(
        network::delete_msa_cache("../evil")
            .get("success")
            .and_then(|v| v.as_bool()),
        Some(false)
    );
    assert_eq!(
        network::delete_msa_cache("gens-foo/bar")
            .get("success")
            .and_then(|v| v.as_bool()),
        Some(false)
    );
    assert_eq!(
        network::delete_msa_cache("other-123")
            .get("success")
            .and_then(|v| v.as_bool()),
        Some(false)
    );

    with_temp_sandbox(|root| {
        let cache_dir = root.join("msa-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        let valid_label = "gens-11111111-2222-3333-4444-555555555555";
        let file = cache_dir.join(format!("{}.json", valid_label));
        std::fs::write(&file, b"{}").unwrap();
        assert_eq!(
            network::delete_msa_cache("gens-test-session")
                .get("success")
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            network::delete_msa_cache(valid_label)
                .get("success")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(!file.exists());
    });

    // HTTPS & domain allowlist checks
    assert!(
        game_validation::assert_allowed_https_url(
            "https://cdn.modrinth.com/data/abc.jar",
            "test",
            game_validation::ALLOWED_DOWNLOAD_DOMAINS
        )
        .is_ok()
    );
    assert!(
        game_validation::assert_allowed_https_url(
            "http://cdn.modrinth.com/data/abc.jar",
            "test",
            game_validation::ALLOWED_DOWNLOAD_DOMAINS
        )
        .is_err()
    );
    assert!(
        game_validation::assert_allowed_https_url(
            "https://127.0.0.1/evil.jar",
            "test",
            game_validation::ALLOWED_DOWNLOAD_DOMAINS
        )
        .is_err()
    );
    assert!(
        game_validation::assert_allowed_https_url(
            "https://evil-github.com/a/b",
            "test",
            game_validation::ALLOWED_DOWNLOAD_DOMAINS
        )
        .is_err()
    );
}

// ---------------------------------------------------------------------------
// 2. Archives ZIP Security (Zip-Slip, Symlink, Batch Limits)
// ---------------------------------------------------------------------------

#[test]
fn test_zip_slip_and_symlink_blocked() {
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    with_temp_sandbox(|root| {
        let dst = root.join("zip_out");

        // 1. Zip-Slip entry (`../escape.txt`)
        let slip_zip = root.join("slip.zip");
        {
            let f = std::fs::File::create(&slip_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
        }
        assert!(archive::extract_zip(&slip_zip.to_string_lossy(), &dst.to_string_lossy()).is_err());
        assert!(!root.join("escape.txt").exists());

        // 2. Symlink inside ZIP (Unix mode S_IFLNK = 0o120000)
        let sym_zip = root.join("sym.zip");
        {
            let f = std::fs::File::create(&sym_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zw.add_symlink("evil_link", "/etc/passwd", opts).unwrap();
            zw.finish().unwrap();
        }
        assert!(archive::extract_zip(&sym_zip.to_string_lossy(), &dst.to_string_lossy()).is_err());
    });
}

#[test]
fn test_read_zip_text_batch_and_limits() {
    with_temp_sandbox(|root| {
        let src = root.join("mod_src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("fabric.mod.json"), br#"{"id":"demo"}"#).unwrap();
        std::fs::write(src.join("ignored.tmp"), b"skip").unwrap();

        let zip_a = root.join("mod_a.zip");
        archive::compress_folder(
            None,
            &src.to_string_lossy(),
            &zip_a.to_string_lossy(),
            &["ignored.tmp".into()],
        )
        .unwrap();

        let outside = root.join("..").join("outside.zip");
        let batch = archive::read_zip_text_batch(
            &[
                json!(zip_a.to_string_lossy()),
                json!(outside.to_string_lossy()),
            ],
            &["fabric.mod.json".into()],
        );
        assert_eq!(batch.get("success").and_then(|v| v.as_bool()), Some(true));
        let results = batch.get("results").and_then(|v| v.as_object()).unwrap();
        assert_eq!(
            results
                .get(zip_a.to_string_lossy().as_ref())
                .and_then(|v| v.get("success"))
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            results
                .get(outside.to_string_lossy().as_ref())
                .and_then(|v| v.get("success"))
                .and_then(|v| v.as_bool()),
            Some(false)
        );

        // Excluded file should not be present in archive
        let miss =
            archive::read_zip_text(&zip_a.to_string_lossy(), &["ignored.tmp".into()]).unwrap();
        assert_eq!(miss.get("success").and_then(|v| v.as_bool()), Some(false));

        // > 500 batch items must be rejected
        let too_many: Vec<Value> = (0..501).map(|i| json!(format!("m{}.jar", i))).collect();
        let rej = archive::read_zip_text_batch(&too_many, &["fabric.mod.json".into()]);
        assert_eq!(rej.get("success").and_then(|v| v.as_bool()), Some(false));
    });
}

// ---------------------------------------------------------------------------
// 3. Filesystem Ops & Sandbox Security
// ---------------------------------------------------------------------------

#[test]
fn test_fs_ops_crud_encodings_tail_and_denylist() {
    with_temp_sandbox(|root| {
        let dir = root.join("instances").join("demo");
        let r = fs_ops::handle_fs("fs:mkdir", &json!([dir.to_string_lossy()]));
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));

        let fpath = dir.join("data.txt");
        let payload = "A".repeat(4096) + "TAIL_MARKER_END";
        let r = fs_ops::handle_fs("fs:writeFile", &json!([fpath.to_string_lossy(), payload]));
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));

        // readTail returns bounded suffix
        let tail = fs_ops::handle_fs("fs:readTail", &json!([fpath.to_string_lossy(), 1024]));
        assert_eq!(tail.get("ok").and_then(|v| v.as_bool()), Some(true));
        let tail_str = tail.get("data").and_then(|v| v.as_str()).unwrap();
        assert_eq!(tail_str.len(), 1024);
        assert!(tail_str.ends_with("TAIL_MARKER_END"));

        // Encodings: hex, base64, raw __bytes_b64, invalid encoding
        let small = dir.join("small.bin");
        fs_ops::handle_fs(
            "fs:writeFile",
            &json!([small.to_string_lossy(), { "__bytes_b64": encoding::base64_encode(b"hi!") }]),
        );
        let hex_r = fs_ops::handle_fs("fs:readFile", &json!([small.to_string_lossy(), "hex"]));
        assert_eq!(hex_r.get("data").and_then(|v| v.as_str()), Some("686921"));
        let bad_enc =
            fs_ops::handle_fs("fs:readFile", &json!([small.to_string_lossy(), "utf16le"]));
        assert_eq!(bad_enc.get("ok").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(
            bad_enc.pointer("/error/code").and_then(|v| v.as_str()),
            Some("EINVAL")
        );

        // stat, readdir, copyFile, rename, unlink, access
        let st = fs_ops::handle_fs("fs:stat", &json!([small.to_string_lossy()]));
        assert_eq!(st.pointer("/data/size").and_then(|v| v.as_u64()), Some(3));
        assert_eq!(
            st.pointer("/data/isFile").and_then(|v| v.as_bool()),
            Some(true)
        );

        let copied = dir.join("copied.bin");
        assert_eq!(
            fs_ops::handle_fs(
                "fs:copyFile",
                &json!([small.to_string_lossy(), copied.to_string_lossy()])
            )
            .get("ok")
            .and_then(|v| v.as_bool()),
            Some(true)
        );
        let renamed = dir.join("renamed.bin");
        assert_eq!(
            fs_ops::handle_fs(
                "fs:rename",
                &json!([copied.to_string_lossy(), renamed.to_string_lossy()])
            )
            .get("ok")
            .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            fs_ops::handle_fs("fs:unlink", &json!([renamed.to_string_lossy()]))
                .get("ok")
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        // Denylist protections: cannot delete root, java/, horizon/, or read .secret_key
        for blocked_del in [
            root.to_path_buf(),
            root.join("java"),
            root.join("runtime"),
            root.join("horizon"),
            root.join("msa-cache"),
        ] {
            let res = fs_ops::handle_fs("fs:rm", &json!([blocked_del.to_string_lossy()]));
            assert_eq!(res.get("ok").and_then(|v| v.as_bool()), Some(false));
            assert_eq!(
                res.pointer("/error/code").and_then(|v| v.as_str()),
                Some("EACCES")
            );
        }
        let secret_w = fs_ops::handle_fs(
            "fs:writeFile",
            &json!([root.join(".secret_key").to_string_lossy(), "hacked"]),
        );
        assert_eq!(secret_w.get("ok").and_then(|v| v.as_bool()), Some(false));

        // Unknown channel returns EINVAL
        let unk = fs_ops::handle_fs("fs:unknownOp", &json!([]));
        assert_eq!(unk.get("ok").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(
            unk.pointer("/error/code").and_then(|v| v.as_str()),
            Some("EINVAL")
        );
    });
}

// ---------------------------------------------------------------------------
// 4. Game Rules, Maven Coords, Secret Redaction & Java Management
// ---------------------------------------------------------------------------

#[test]
fn test_game_rules_maven_vars_and_secret_redaction() {
    let mut feats = HashSet::new();
    feats.insert("is_demo_user".to_string());

    // Multi-rule allow + disallow override
    let rules = json!([
        { "action": "allow" },
        { "action": "disallow", "os": { "name": "osx" } }
    ]);
    assert!(game::eval_rules_full(
        Some(&rules),
        "windows",
        "x86_64",
        &feats
    ));
    assert!(!game::eval_rules_full(Some(&rules), "osx", "arm64", &feats));

    // Feature rule matching
    let demo_rule = json!([
        { "action": "allow", "features": { "is_demo_user": true } }
    ]);
    assert!(game::eval_rules_full(
        Some(&demo_rule),
        "linux",
        "x86_64",
        &feats
    ));
    assert!(!game::eval_rules_full(
        Some(&demo_rule),
        "linux",
        "x86_64",
        &HashSet::new()
    ));

    // Maven coordinates
    assert_eq!(
        game::maven_coord_to_path("org.lwjgl:lwjgl:3.3.3").as_deref(),
        Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar")
    );
    assert_eq!(
        game::maven_coord_to_path("org.lwjgl:lwjgl:3.3.3:natives-windows").as_deref(),
        Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar")
    );
    assert_eq!(game::maven_coord_to_path("invalid"), None);

    // Template variable substitution
    let mut vars = HashMap::new();
    vars.insert("${auth_player_name}", "Steve".to_string());
    vars.insert("${version_name}", "1.21.4".to_string());
    assert_eq!(
        game::substitute_vars(
            "--username ${auth_player_name} --version ${version_name}",
            &vars
        ),
        "--username Steve --version 1.21.4"
    );

    // Log secret redaction
    let line = "Auth header Bearer eyJ_SUPER_SECRET_TOKEN_12345 failed";
    let safe = game::redact_secret(line, Some("eyJ_SUPER_SECRET_TOKEN_12345"));
    assert!(!safe.contains("eyJ_SUPER_SECRET_TOKEN_12345"));
    assert!(safe.contains("[REDACTED]"));
    assert_eq!(game::redact_secret("normal line", None), "normal line");
}

#[test]
fn test_java_delete_bounds_and_executable_validation() {
    assert!(game_validation::validate_java_executable("cmd.exe").is_err());
    assert!(game_validation::validate_java_executable("powershell.exe").is_err());
    assert!(game_validation::validate_java_executable(r"\\evil\share\java.exe").is_err());
    assert!(game_validation::validate_java_executable("java\0.exe").is_err());
    assert!(game_validation::validate_java_executable("relative/bin/java.exe").is_err());

    with_temp_sandbox(|root| {
        // Java inside temp_dir() (even under bin/) must be blocked by the anti-temp guard
        let temp_java = root
            .join("java")
            .join("jre21")
            .join("bin")
            .join("javaw.exe");
        std::fs::create_dir_all(temp_java.parent().unwrap()).unwrap();
        std::fs::write(&temp_java, b"fake").unwrap();
        assert!(game_validation::validate_java_executable(&temp_java.to_string_lossy()).is_err());

        let bad_dir_java = root
            .join("java")
            .join("jre21")
            .join("notbin")
            .join("javaw.exe");
        std::fs::create_dir_all(bad_dir_java.parent().unwrap()).unwrap();
        std::fs::write(&bad_dir_java, b"fake").unwrap();
        assert!(
            game_validation::validate_java_executable(&bad_dir_java.to_string_lossy()).is_err()
        );

        assert_eq!(
            game::delete_java(&json!(7))
                .get("success")
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            game::delete_java(&json!(99))
                .get("success")
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        let jre21 = root.join("java").join("jre21");
        assert_eq!(
            game::delete_java(&json!({ "version": 21 }))
                .get("success")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(!jre21.exists());
    });
}

// ---------------------------------------------------------------------------
// 5. Ping Address Parsing, IPv6 SSRF & NBT Limits
// ---------------------------------------------------------------------------

#[test]
fn test_ping_address_parsing_and_ipv6_cgnat_ssrf() {
    assert_eq!(
        ping::parse_address("play.hypixel.net"),
        ("play.hypixel.net".to_string(), 25565)
    );
    assert_eq!(
        ping::parse_address("  mc.example.org:25570  "),
        ("mc.example.org".to_string(), 25570)
    );
    assert_eq!(
        ping::parse_address("[2001:db8::1]:25566"),
        ("2001:db8::1".to_string(), 25566)
    );
    assert_eq!(ping::parse_address("[::1]"), ("::1".to_string(), 25565));

    // IPv6 & CGNAT & multicast SSRF protection
    for blocked in [
        "::1",
        "::",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "100.64.0.1",
        "224.0.0.1",
    ] {
        let ip: IpAddr = blocked.parse().unwrap();
        assert!(
            ping::is_private_or_reserved_ip(ip),
            "expected {} blocked",
            blocked
        );
    }
    for allowed in ["1.1.1.1", "2606:4700:4700::1111"] {
        let ip: IpAddr = allowed.parse().unwrap();
        assert!(
            !ping::is_private_or_reserved_ip(ip),
            "expected {} allowed",
            allowed
        );
    }
}

#[test]
fn test_nbt_gzip_types_and_max_depth_guard() {
    use flate2::Compression;
    use flate2::write::GzEncoder;

    // Build a compound containing int + long + string, then gzip it
    let mut raw = vec![10, 0, 0];
    // TAG_Int "port" = 25565
    raw.push(3);
    raw.extend_from_slice(&[0, 4]);
    raw.extend_from_slice(b"port");
    raw.extend_from_slice(&25565i32.to_be_bytes());
    // TAG_Long "time" = 1234567890123
    raw.push(4);
    raw.extend_from_slice(&[0, 4]);
    raw.extend_from_slice(b"time");
    raw.extend_from_slice(&1_234_567_890_123i64.to_be_bytes());
    raw.push(0); // TAG_End

    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw).unwrap();
    let gz = enc.finish().unwrap();

    let parsed = nbt::parse_nbt(&gz).unwrap();
    assert_eq!(
        parsed.pointer("/value/port/value").and_then(|v| v.as_i64()),
        Some(25565)
    );
    let expected_long: i64 = 1_234_567_890_123;
    assert_eq!(
        parsed.pointer("/value/time/value"),
        Some(&json!([
            (expected_long >> 32) as i32,
            (expected_long & 0xffffffff) as i32
        ]))
    );

    // Excessive nesting depth (> 64) must be rejected
    let mut deep = Vec::new();
    for _ in 0..70 {
        deep.extend_from_slice(&[10, 0, 1, b'a']);
    }
    deep.resize(deep.len() + 70, 0);
    assert!(nbt::parse_nbt(&deep).is_err());
}

#[test]
fn test_audit_remediation_security_and_murmur2() {
    // 1. read_horizon_json must block "auth" category (matching renderer denylist)
    assert!(horizon::read_horizon_json("auth", "token_google.json").is_err());

    // 2. Streaming compute_cf_murmur2 must strip whitespace and match MurmurHash2 (seed=1)
    with_temp_sandbox(|root| {
        let f1 = root.join("mod_clean.jar");
        let f2 = root.join("mod_ws.jar");
        std::fs::write(&f1, b"HelloWorld12345").unwrap();
        std::fs::write(&f2, b"Hello \t\r\nWorld 12345").unwrap();
        let h1 = network::compute_cf_murmur2(&f1).unwrap();
        let h2 = network::compute_cf_murmur2(&f2).unwrap();
        assert_eq!(h1, h2);
        assert_ne!(h1, 0);

        // 3. cleanup_stale_temp_files only removes .tmp.* older than max_age
        let normal = root.join("keep.json");
        let tmp_fresh = root.join("data.json.tmp.123.1");
        std::fs::write(&normal, b"{}").unwrap();
        std::fs::write(&tmp_fresh, b"{}").unwrap();
        let removed_old =
            sandbox::cleanup_stale_temp_files(root, std::time::Duration::from_secs(3600));
        assert_eq!(removed_old, 0);
        assert!(tmp_fresh.exists());
        let removed_zero = sandbox::cleanup_stale_temp_files(root, std::time::Duration::ZERO);
        assert_eq!(removed_zero, 1);
        assert!(!tmp_fresh.exists());
        assert!(normal.exists());

        // 4. write_horizon_json / read_horizon_json must block sensitive root files
        assert!(horizon::write_horizon_json("root", "horizon_version.json", &json!({})).is_err());
        assert!(horizon::write_horizon_json("root", "horizon_settings.json", &json!({})).is_err());
        std::fs::create_dir_all(root.join("Horizon")).unwrap();
        std::fs::write(
            root.join("Horizon").join("horizon_version.json"),
            r#"{"version":"1"}"#,
        )
        .unwrap();
        let read_res = horizon::read_horizon_json("root", "horizon_version.json").unwrap();
        assert_eq!(
            read_res.get("exists").and_then(|v| v.as_bool()),
            Some(false)
        );

        // 5. compress_folder must exclude bin/.machine_id and bin/salt.key
        let bin_dir = root.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(bin_dir.join(".machine_id"), b"secret-id").unwrap();
        std::fs::write(bin_dir.join("salt.key"), b"secret-salt").unwrap();
        std::fs::write(bin_dir.join("public.txt"), b"ok").unwrap();
        let out_zip = root.join("bin_dump.zip");
        archive::compress_folder(
            None,
            &bin_dir.to_string_lossy(),
            &out_zip.to_string_lossy(),
            &[],
        )
        .unwrap();
        let f = std::fs::File::open(&out_zip).unwrap();
        let za = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = za
            .file_names()
            .filter_map(|r| r.ok().map(|s| s.into_owned()))
            .collect();
        assert!(
            !names
                .iter()
                .any(|n| n.contains(".machine_id") || n.contains("salt.key"))
        );
        assert!(names.iter().any(|n| n == "public.txt"));
    });
}
