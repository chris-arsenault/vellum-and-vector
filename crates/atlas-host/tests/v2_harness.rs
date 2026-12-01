#![cfg(not(target_arch = "wasm32"))]
use std::process::Command;

#[test]
fn retired_commands_and_flags_fail_before_contacting_a_host() {
    for args in [
        &["world", "--recipe", "legacy"][..],
        &["experiment", "run", "recipe.json"],
        &["resume", "job"],
        &["city", "--at", "0,0"],
        &["real", "--at", "0,0"],
        &["census", "--full-history"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_local_atlas"))
            .args(args)
            .env("ATLAS_LOCAL_HOST", "127.0.0.1")
            .env("ATLAS_LOCAL_PORT", "1")
            .output()
            .unwrap();
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(!result.status.success());
        assert!(error.contains("Unsupported V2"), "{args:?}: {error}");
    }
}

#[test]
fn a_plain_world_command_ignores_the_historical_kept_world_and_calls_v2() {
    let home = std::env::temp_dir().join(format!("atlas-harness-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("world.json"), b"historical world").unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let process = Command::new(env!("CARGO_BIN_EXE_local_atlas"))
        .arg("world")
        .env("ATLAS_LOCAL_HOME", &home)
        .env("ATLAS_LOCAL_HOST", "127.0.0.1")
        .env("ATLAS_LOCAL_PORT", port.to_string())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut request = server
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap()
        .expect("V2 candidate request");
    let endpoint = request.url().to_owned();
    let body: serde_json::Value = ciborium::from_reader(request.as_reader()).unwrap();
    request.respond(tiny_http::Response::empty(503)).unwrap();
    let output = process.wait_with_output().unwrap();
    std::fs::remove_dir_all(home).unwrap();
    assert!(!output.status.success());
    assert_eq!(endpoint, "/api/maps/editing");
    assert_eq!(body["method"], "geology");
    assert_eq!(body["args"][0]["action"], "start");
}
