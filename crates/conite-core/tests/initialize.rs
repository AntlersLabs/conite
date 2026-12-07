//! First-start database initialization, using fake MariaDB tools.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Config, Conite, Paths, ServiceKind};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-init-{name}-{}", std::process::id()));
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

fn wait_for(mut check: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn first_start_initializes_mysql_then_launches_it() {
    let (root, paths) = temp_paths("mysql");
    let binary = root.join("mariadbd");
    let installer = root.join("mariadb-install-db");

    fs::write(
        &binary,
        "#!/bin/sh\necho 'fake mariadb running'\ntrap 'echo stopping; exit 0' TERM\nwhile true; do sleep 1; done\n",
    )
    .expect("write fake mariadbd");
    fs::write(
        &installer,
        "#!/bin/sh\nfor arg in \"$@\"; do case \"$arg\" in --datadir=*) data=\"${arg#--datadir=}\" ;; esac; done\nmkdir -p \"$data/mysql\"\n: > \"$data/ibdata1\"\n: > \"$data/aria_log_control\"\necho global_priv > \"$data/mysql/global_priv.frm\"\necho 'initialized'\n",
    )
    .expect("write fake installer");
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).expect("chmod binary");
    fs::set_permissions(&installer, fs::Permissions::from_mode(0o755)).expect("chmod installer");

    let mut config = Config::default();
    let mysql = config
        .services
        .get_mut(&ServiceKind::Mysql)
        .expect("mysql settings");
    mysql.binary = Some(binary.to_string_lossy().into_owned());
    mysql.port = 6398;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths);
    conite
        .initialize(ServiceKind::Mysql)
        .expect("start initializer");
    wait_for(
        || {
            conite
                .snapshot()
                .iter()
                .any(|s| s.kind == ServiceKind::Mysql && s.data_ready && s.stopped())
        },
        "the data directory to initialize",
    );

    conite
        .start(ServiceKind::Mysql)
        .expect("start initialized MySQL");
    wait_for(
        || {
            conite
                .snapshot()
                .iter()
                .any(|s| s.kind == ServiceKind::Mysql && s.running())
        },
        "the service to run after initialization",
    );

    conite.stop(ServiceKind::Mysql);
    wait_for(
        || {
            conite
                .snapshot()
                .iter()
                .any(|s| s.kind == ServiceKind::Mysql && s.stopped())
        },
        "the service to stop",
    );
    let _ = fs::remove_dir_all(root);
}
