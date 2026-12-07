//! Managed Rust toolchain + Axum project creation, end to end.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::provision::{self, ProjectKind};
use conite_core::{Config, Conite, Framework, Paths, ServiceKind};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-rust-{name}-{}", std::process::id()));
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

#[test]
#[ignore = "network: downloads the Rust toolchain and crates"]
fn creates_and_runs_an_axum_project() {
    let (root, paths) = temp_paths("axum");
    let mut report = |label: &str, percent: Option<f32>| {
        eprintln!(
            "{label} {}",
            percent
                .map(|p| format!("{:.0}%", p * 100.0))
                .unwrap_or_default()
        );
    };
    let rust = provision::ensure_rust(&paths, &mut report).expect("install Rust");
    assert!(
        rust.cargo.is_file(),
        "managed cargo exists: {:?}",
        rust.cargo
    );

    let target = root.join("rust-app");
    let binary = provision::create_rust_project(
        &paths,
        &rust,
        &target,
        "Rust App",
        ProjectKind::Axum,
        &mut report,
    )
    .expect("create Axum project");
    assert!(binary.is_file(), "built binary exists: {:?}", binary);
    let source = fs::read_to_string(target.join("src/main.rs")).expect("main.rs");
    assert!(source.contains("axum::serve"), "{source}");

    // Serve it through Conite with a fake nginx, like the other site tests.
    let nginx = root.join("nginx");
    fs::write(
        &nginx,
        "#!/bin/sh\ncase \" $* \" in *\" -s reload \"*) exit 0 ;; esac\ntrap 'exit 0' TERM\nwhile true; do sleep 1; done\n",
    )
    .expect("write fake nginx");
    fs::set_permissions(&nginx, fs::Permissions::from_mode(0o755)).expect("chmod nginx");
    let mut config = Config::default();
    let nginx_settings = config
        .services
        .get_mut(&ServiceKind::Nginx)
        .expect("nginx settings");
    nginx_settings.binary = Some(nginx.to_string_lossy().into_owned());
    nginx_settings.port = 8097;
    nginx_settings.autostart = false;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths.clone());
    let site = conite
        .add_site_with_port(&target, 8125)
        .expect("register the Rust site");
    assert_eq!(site.framework, Framework::Rust);
    let url = conite
        .serve_site_blocking(site.id)
        .expect("serve the Rust site");
    assert_eq!(url, "http://rust-app.localhost:8097");
    let vhost = conite
        .paths()
        .service_data(ServiceKind::Nginx)
        .join("nginx/sites")
        .join(format!("site-{}.conf", site.id));
    let text = fs::read_to_string(&vhost).expect("vhost");
    let port = text
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("proxy_pass http://127.0.0.1:")
                .and_then(|rest| rest.strip_suffix(';'))
                .and_then(|port| port.parse::<u16>().ok())
        })
        .expect("proxy_pass port");
    let address = format!("http://127.0.0.1:{port}/");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut body = String::new();
    while Instant::now() < deadline {
        if let Ok(mut response) = ureq::get(&address).call() {
            body = response.body_mut().read_to_string().unwrap_or_default();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        body.contains("Axum"),
        "the Axum app served its page: {body:?}"
    );
    conite.stop_site(site.id);
    conite.shutdown();

    let actix_target = root.join("actix-app");
    let actix_binary = provision::create_rust_project(
        &paths,
        &rust,
        &actix_target,
        "Actix App",
        ProjectKind::Actix,
        &mut report,
    )
    .expect("create Actix project");
    assert!(actix_binary.is_file(), "the Actix binary was built");

    let _ = fs::remove_dir_all(root);
}
