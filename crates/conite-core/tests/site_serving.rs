//! Starting a site: PHP development server, nginx vhost and stop path.
//!
//! Uses a fake managed PHP and a fake nginx so the test exercises Conite's orchestration on any
//! Unix CI machine without downloading or installing anything system-wide.

#![cfg(unix)]

use std::fs;
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Config, Conite, Paths, ServiceKind, provision};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-serve-{name}-{}", std::process::id()));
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

fn write_executable(path: &std::path::Path, body: &str) {
    fs::write(path, body).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod script");
}

#[test]
fn starts_and_stops_a_site_behind_nginx() {
    let (root, paths) = temp_paths("site");

    // Fake managed PHP: the only argument Conite's serve path needs is --port.
    let php_dir = provision::php_install_dir(&paths);
    fs::create_dir_all(&php_dir).expect("php dir");
    write_executable(
        &php_dir.join("php"),
        "#!/bin/sh\nport=\"\"\nfor arg in \"$@\"; do case \"$arg\" in --port=*) port=\"${arg#--port=}\" ;; esac; done\nexec python3 -m http.server \"$port\" --bind 127.0.0.1\n",
    );
    fs::write(php_dir.join("php.ini"), "").expect("php.ini");

    // Fake nginx: stays alive when started, exits successfully on -s reload.
    let nginx = root.join("nginx");
    write_executable(
        &nginx,
        "#!/bin/sh\ncase \" $* \" in *\" -s reload \"*) exit 0 ;; esac\ntrap 'exit 0' TERM\nwhile true; do sleep 1; done\n",
    );

    let project = root.join("my-app");
    fs::create_dir_all(project.join("public")).expect("project");
    fs::write(
        project.join("composer.json"),
        r#"{"require":{"laravel/framework":"^12.0"}}"#,
    )
    .expect("composer.json");
    fs::write(project.join("artisan"), "<?php\n").expect("artisan");
    fs::write(project.join("public/index.php"), "<?php echo 'hello';\n").expect("index");

    let mut config = Config::default();
    let nginx_settings = config
        .services
        .get_mut(&ServiceKind::Nginx)
        .expect("nginx settings");
    nginx_settings.binary = Some(nginx.to_string_lossy().into_owned());
    nginx_settings.port = 8099;
    nginx_settings.autostart = false;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths.clone());
    let site = conite
        .add_site_with_port(&project, 8123)
        .expect("register site");
    assert_eq!(site.port, 8123);
    assert_eq!(site.url(), "http://localhost:8123");

    let url = conite.serve_site_blocking(site.id).expect("serve site");
    assert_eq!(url, "http://my-app.localhost:8099");
    assert!(conite.site_running(site.id));

    let vhost = conite
        .paths()
        .service_data(ServiceKind::Nginx)
        .join("nginx/sites")
        .join(format!("site-{}.conf", site.id));
    let text = fs::read_to_string(&vhost).expect("nginx vhost");
    assert!(text.contains("listen 127.0.0.1:8123"), "{text}");
    assert!(
        text.contains("server_name my-app.localhost my-app.test;"),
        "the .localhost and .test aliases are both present: {text}"
    );
    let php_port = text
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("proxy_pass http://127.0.0.1:")
                .and_then(|rest| rest.strip_suffix(';'))
                .and_then(|port| port.parse::<u16>().ok())
        })
        .expect("proxy_pass port");
    let deadline = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(("127.0.0.1", php_port)).is_err() {
        assert!(
            Instant::now() < deadline,
            "the fake PHP server didn't listen"
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    conite.stop_site(site.id);
    assert!(!conite.site_running(site.id));
    assert!(!vhost.exists(), "stopping a site removes its vhost");

    conite.shutdown();
    let _ = fs::remove_dir_all(root);
}
