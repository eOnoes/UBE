#![cfg(windows)]

use std::{fs, path::Path, process::Command};

#[test]
fn packaged_street_records_content_errors_and_keeps_console_when_file_logging_fails() {
    let temp = std::env::temp_dir().join(format!(
        "ube-street-logs-{}",
        engine::AssetId::random().unwrap()
    ));
    let install = temp.join("Installed Street");
    let profile = temp.join("profile");
    fs::create_dir_all(&install).unwrap();
    fs::create_dir(&profile).unwrap();
    let game = install.join("Integrated Street.exe");
    fs::copy(env!("CARGO_BIN_EXE_engine-street"), &game).unwrap();
    fs::write(install.join("assets.pak"), b"damaged pack").unwrap();

    let run = |profile: &Path| {
        let output = Command::new(&game)
            .current_dir(&temp)
            .env("APPDATA", profile)
            .env_remove("UBE_ASSET_ROOT")
            .env("RUST_LOG", "info")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let console = String::from_utf8(output.stdout).unwrap();
        assert!(
            console.contains("assets.pak")
                && console.contains("pack file length/type exceeds bounds"),
            "{console}"
        );
        String::from_utf8(output.stderr).unwrap()
    };

    run(&profile);
    let logs = Path::new("ubeexamples/integratedstreet/logs");
    let report = fs::read_to_string(profile.join(logs).join("game-0.log")).unwrap();
    assert!(
        report.contains("assets.pak") && report.contains("pack file length/type exceeds bounds"),
        "{report}"
    );

    let fallback = temp.join("fallback");
    fs::create_dir_all(fallback.join(logs).join("session-0.lock")).unwrap();
    assert!(run(&fallback).contains("Game log unavailable"));
    assert!(!install.join("logs").exists());
    fs::remove_dir_all(temp).unwrap();
}
