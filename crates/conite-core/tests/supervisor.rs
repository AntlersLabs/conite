//! End-to-end supervisor test with a fake service binary: no MySQL/Redis install needed.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Config, Conite, Paths, ServiceKind};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let paths = Paths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        logs_dir: root.join("data/logs"),
        bin_dir: root.join("data/bin"),
        run_dir: root.join("data/run"),
        config_file: root.join("config/conite.json"),
    };
    paths.ensure().expect("test paths");
    (root, paths)
}

fn wait_until(mut check: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn starts_streams_and_stops_a_service() {
    let (root, paths) = temp_paths("supervisor");
    let script = root.join("redis-server");
    fs::write(
        &script,
        "#!/bin/sh\necho 'fake redis starting'\necho 'ready to accept connections' >&2\ntrap 'echo stopping; exit 0' TERM\nwhile true; do sleep 1; done\n",
    )
    .expect("write fake service");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod fake service");

    let mut config = Config::default();
    let redis = config
        .services
        .get_mut(&ServiceKind::Redis)
        .expect("redis settings");
    redis.binary = Some(script.to_string_lossy().into_owned());
    redis.port = 6399;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths);

    conite.start(ServiceKind::Redis).expect("start fake redis");
    wait_until(
        || {
            conite
                .snapshot()
                .iter()
                .any(|s| s.kind == ServiceKind::Redis && s.running())
        },
        "the service to report Running",
    );

    wait_until(
        || {
            conite
                .logs(ServiceKind::Redis, 50)
                .iter()
                .any(|line| line.text.contains("ready to accept connections"))
        },
        "the service's stderr to reach the log ring",
    );

    conite.stop(ServiceKind::Redis);
    wait_until(
        || {
            conite
                .snapshot()
                .iter()
                .any(|s| s.kind == ServiceKind::Redis && s.stopped())
        },
        "the service to stop",
    );

    let log = conite.logs(ServiceKind::Redis, 200);
    assert!(
        log.iter()
            .any(|line| line.text.contains("fake redis starting")),
        "stdout is captured: {log:?}"
    );
    assert!(
        log.iter().any(|line| line.text.contains("stopping")),
        "the graceful stop is logged: {log:?}"
    );
    let log_path = conite.log_file(ServiceKind::Redis);
    assert!(log_path.is_file(), "a log file is written");
    let text = fs::read_to_string(&log_path).expect("read log file");
    for line in text.lines() {
        assert!(
            line.len() > 24,
            "each line has a timestamp and a stream tag: {line:?}"
        );
        assert!(
            line.as_bytes()[4] == b'-' && line.as_bytes()[7] == b'-',
            "line starts with a date: {line:?}"
        );
        assert!(
            line.contains(" [out] ") || line.contains(" [err] ") || line.contains(" [sys] "),
            "line keeps its stream tag: {line:?}"
        );
    }

    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_missing_binary_fails_with_an_actionable_message() {
    let (root, paths) = temp_paths("missing");
    let mut config = Config::default();
    let nginx = config
        .services
        .get_mut(&ServiceKind::Nginx)
        .expect("nginx settings");
    nginx.binary = Some("/definitely/not/conite/nginx".to_owned());
    nginx.port = 8099;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths);
    let error = conite
        .start(ServiceKind::Nginx)
        .expect_err("missing binary must fail");
    assert!(
        error.contains("isn't installed"),
        "the error names the fix: {error}"
    );
    let _ = fs::remove_dir_all(root);
}
