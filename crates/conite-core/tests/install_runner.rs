//! The installer runner, exercised with a fake plan so no system package is touched.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Config, Conite, InstallMethod, InstallPlan, InstallState, Paths, ServiceKind};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-install-{name}-{}", std::process::id()));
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
    Config::default().save(&paths).expect("config");
    (root, paths)
}

fn wait_for(mut check: impl FnMut() -> bool, what: &str) {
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
fn a_direct_plan_installs_and_reports_done() {
    let (root, paths) = temp_paths("direct");
    let target = paths.bin_dir.join("fake");
    let script = format!(
        "mkdir -p '{}' && printf '#!/bin/sh\\nexit 0\\n' > '{}' && chmod +x '{}'",
        target.display(),
        target.join("redis-server").display(),
        target.join("redis-server").display()
    );
    let plan = InstallPlan {
        manager: "test".to_owned(),
        packages: vec!["redis".to_owned()],
        command: vec!["sh".to_owned(), "-c".to_owned(), script],
        display: "sh -c fake-install".to_owned(),
        method: InstallMethod::Direct,
        admin: false,
        note: "test plan".to_owned(),
        download: None,
    };

    let (conite, _events) = Conite::open_at(paths);
    conite
        .install_with_plan(ServiceKind::Redis, plan)
        .expect("start fake installer");
    wait_for(
        || conite.install_state(ServiceKind::Redis) == InstallState::Done,
        "the installer to report Done",
    );
    assert!(
        conite
            .snapshot()
            .iter()
            .any(|s| s.kind == ServiceKind::Redis && s.installed())
    );
    assert!(
        conite
            .install_log(ServiceKind::Redis, 50)
            .iter()
            .any(|line| line.contains("installed"))
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_terminal_plan_finishes_when_the_binary_appears() {
    let (root, paths) = temp_paths("terminal");
    let target = paths.bin_dir.join("fake");
    let script = format!(
        "sleep 0.2; mkdir -p '{}' && printf '#!/bin/sh\\nexit 0\\n' > '{}' && chmod +x '{}'; sleep 3",
        target.display(),
        target.join("redis-server").display(),
        target.join("redis-server").display()
    );
    let plan = InstallPlan {
        manager: "test".to_owned(),
        packages: vec![],
        command: vec!["sh".to_owned(), "-c".to_owned(), script],
        display: "sh -c terminal-install".to_owned(),
        method: InstallMethod::Terminal,
        admin: true,
        note: "test terminal plan".to_owned(),
        download: None,
    };

    let (conite, _events) = Conite::open_at(paths);
    conite
        .install_with_plan(ServiceKind::Redis, plan)
        .expect("start fake terminal installer");
    wait_for(
        || conite.install_state(ServiceKind::Redis) == InstallState::Done,
        "the terminal watcher to find the binary",
    );
    assert!(
        conite
            .snapshot()
            .iter()
            .any(|s| s.kind == ServiceKind::Redis && s.installed())
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_failed_plan_reports_the_exit_code() {
    let (root, paths) = temp_paths("failed");
    let plan = InstallPlan {
        manager: "test".to_owned(),
        packages: vec![],
        command: vec!["sh".to_owned(), "-c".to_owned(), "exit 3".to_owned()],
        display: "sh -c exit-3".to_owned(),
        method: InstallMethod::Direct,
        admin: false,
        note: "test plan".to_owned(),
        download: None,
    };

    let (conite, _events) = Conite::open_at(paths);
    conite
        .install_with_plan(ServiceKind::Redis, plan)
        .expect("start fake installer");
    wait_for(
        || conite.install_state(ServiceKind::Redis).failed(),
        "the installer to report failure",
    );
    let InstallState::Failed { message } = conite.install_state(ServiceKind::Redis) else {
        panic!("expected Failed");
    };
    assert!(
        message.contains("exit code 3"),
        "message carries the code: {message}"
    );
    let _ = fs::remove_dir_all(root);
}
