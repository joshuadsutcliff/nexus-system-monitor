use std::fs;

use update_feed::{Config, build_feed, parse_exclude_keys, rfc3339};

fn setup(tag: &str) -> (std::path::PathBuf, minisign::KeyPair, Config) {
    let root = std::env::temp_dir().join(format!("update-feed-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let assets = root.join("assets");
    let out = root.join("out");
    fs::create_dir_all(&assets).unwrap();
    fs::write(
        assets.join("NexusMonitor-Linux-9.9.9.AppImage"),
        b"appimage bytes",
    )
    .unwrap();
    fs::write(
        assets.join("NexusMonitor-Windows-Portable-9.9.9.zip"),
        b"zip bytes",
    )
    .unwrap();
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let sk_path = root.join("test.key");
    fs::write(&sk_path, kp.sk.to_box(None).unwrap().into_string()).unwrap();
    let cfg = Config {
        assets_dir: assets,
        version: "9.9.9".into(),
        notes: "test notes".into(),
        base_url: "https://example.test/dl/".into(),
        secret_key_file: sk_path,
        out_dir: out,
        exclude_keys: Vec::new(),
    };
    (root, kp, cfg)
}

#[test]
fn feed_round_trips_and_verifies() {
    let (root, kp, cfg) = setup("ok");
    let n = build_feed(&cfg).unwrap();
    assert_eq!(n, 2);
    let pk = kp.pk.to_base64();
    let bytes = fs::read(cfg.out_dir.join("latest.json")).unwrap();
    let sig = fs::read_to_string(cfg.out_dir.join("latest.json.minisig")).unwrap();
    let feed = nexus_update::feed::parse_and_verify(&bytes, &sig, &pk).unwrap();
    assert_eq!(feed.version, "9.9.9");
    assert_eq!(feed.notes, "test notes");
    let a = &feed.assets["linux-x86_64-appimage"];
    assert_eq!(
        a.url,
        "https://example.test/dl/NexusMonitor-Linux-9.9.9.AppImage"
    );
    assert_eq!(a.size, 14);
    assert!(!feed.assets.contains_key("macos-aarch64-app"));

    // Per-asset .minisig verifies with minisign-verify.
    let data = fs::read(cfg.assets_dir.join("NexusMonitor-Linux-9.9.9.AppImage")).unwrap();
    let sig_file = fs::read_to_string(
        cfg.out_dir
            .join("NexusMonitor-Linux-9.9.9.AppImage.minisig"),
    )
    .unwrap();
    assert_eq!(sig_file, a.minisig);
    let vpk = minisign_verify::PublicKey::from_base64(&pk).unwrap();
    let vsig = minisign_verify::Signature::decode(&sig_file).unwrap();
    vpk.verify(&data, &vsig, false).unwrap();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn tampered_feed_fails() {
    let (root, kp, cfg) = setup("bad");
    build_feed(&cfg).unwrap();
    let mut bytes = fs::read(cfg.out_dir.join("latest.json")).unwrap();
    let sig = fs::read_to_string(cfg.out_dir.join("latest.json.minisig")).unwrap();
    let s = String::from_utf8(bytes.clone())
        .unwrap()
        .replace("9.9.9", "9.9.8");
    bytes = s.into_bytes();
    assert!(nexus_update::feed::parse_and_verify(&bytes, &sig, &kp.pk.to_base64()).is_err());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn rfc3339_known_values() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339(1_795_305_600), "2026-11-22T00:00:00Z");
}

#[test]
fn excluded_keys_are_dropped_but_others_stay() {
    let (root, kp, mut cfg) = setup("excl");
    cfg.exclude_keys = parse_exclude_keys(
        "# comment\nwindows-x86_64-portable  # trailing\n\nlinux-x86_64-portable\n",
    );
    assert_eq!(
        cfg.exclude_keys,
        ["windows-x86_64-portable", "linux-x86_64-portable"]
    );
    let n = build_feed(&cfg).unwrap();
    assert_eq!(n, 1);
    let bytes = fs::read(cfg.out_dir.join("latest.json")).unwrap();
    let sig = fs::read_to_string(cfg.out_dir.join("latest.json.minisig")).unwrap();
    let feed = nexus_update::feed::parse_and_verify(&bytes, &sig, &kp.pk.to_base64()).unwrap();
    assert!(!feed.assets.contains_key("windows-x86_64-portable"));
    assert!(feed.assets.contains_key("linux-x86_64-appimage"));
    // The excluded asset file itself is untouched in the assets dir.
    assert!(
        cfg.assets_dir
            .join("NexusMonitor-Windows-Portable-9.9.9.zip")
            .is_file()
    );
    let _ = fs::remove_dir_all(root);
}
