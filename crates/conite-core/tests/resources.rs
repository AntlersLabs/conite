//! Live resource sampling against a real fake service process.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Config, Conite, CoreEvent, Paths, ServiceKind};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-res-{name}-{}", std::process::id()));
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
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn a_running_service_reports_memory_cpu_and_processes() {
    let (root, paths) = temp_paths("sample");
    let script = root.join("redis-server");
    fs::write(
        &script,
        "#!/bin/sh\ntrap 'exit 0' TERM\nwhile true; do sleep 1; done\n",
    )
    .expect("write fake service");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod service");

    let mut config = Config::default();
    let redis = config
        .services
        .get_mut(&ServiceKind::Redis)
        .expect("redis settings");
    redis.binary = Some(script.to_string_lossy().into_owned());
    redis.port = 6400;
    config.save(&paths).expect("save config");

    let (conite, events) = Conite::open_at(paths);
    conite.start(ServiceKind::Redis).expect("start fake redis");
    wait_until(
        || {
            conite
                .snapshot()
                .iter()
                .any(|service| service.kind == ServiceKind::Redis && service.running())
        },
        "the fake service to run",
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut sample = None;
    while Instant::now() < deadline {
        match events.recv_timeout(Duration::from_millis(500)) {
            Ok(CoreEvent::Resources(snapshot)) => {
                if let Some(resource) = snapshot
                    .services
                    .iter()
                    .find(|resource| resource.kind == ServiceKind::Redis)
                {
                    sample = Some((resource.clone(), snapshot));
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    let (resource, snapshot) = sample.expect("a resource sample arrives while the service runs");

    assert!(resource.memory > 0, "the service tree has resident memory");
    assert!(resource.processes >= 1, "the root process is counted");
    assert!(
        snapshot.system_memory_total > 0,
        "system memory is reported"
    );
    assert!(
        snapshot.system_memory_used <= snapshot.system_memory_total,
        "used memory stays within the total"
    );

    conite.stop(ServiceKind::Redis);
    wait_until(
        || {
            conite
                .snapshot()
                .iter()
                .any(|service| service.kind == ServiceKind::Redis && service.stopped())
        },
        "the fake service to stop",
    );
    let _ = fs::remove_dir_all(root);
}
