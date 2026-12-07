//! Managed PHP + Composer + Laravel provisioning, end to end.
//!
//! Network-heavy by nature (PHP, Composer and Packagist), so it is ignored in the normal suite.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Command;

use conite_core::{Config, Conite, Paths, ServiceKind, provision};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-provision-{name}-{}", std::process::id()));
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
#[ignore = "network: downloads PHP, Composer and Laravel"]
fn creates_a_laravel_project_with_managed_php() {
    let (root, paths) = temp_paths("laravel");
    let mut report = |label: &str, percent: Option<f32>| {
        eprintln!(
            "{label} {}",
            percent
                .map(|p| format!("{:.0}%", p * 100.0))
                .unwrap_or_default()
        );
    };

    let php = provision::ensure_php(&paths, &mut report).expect("download PHP");
    assert!(php.cli.is_file(), "managed PHP exists: {:?}", php.cli);
    assert!(php.ini.is_file(), "managed php.ini exists");
    let version = Command::new(&php.cli)
        .arg("-c")
        .arg(&php.ini)
        .args(["-r", "echo PHP_VERSION;"])
        .output()
        .expect("run managed PHP");
    assert!(
        String::from_utf8_lossy(&version.stdout).starts_with("8.4."),
        "managed PHP reports its version"
    );

    let composer =
        provision::ensure_composer(&paths, &php, &mut report).expect("download Composer");
    assert!(composer.is_file());

    let target = root.join("hello-laravel");
    provision::create_laravel(
        &paths,
        &php,
        &composer,
        &target,
        "Hello Laravel",
        "http://localhost:8124",
        provision::ProjectTemplate::Blank,
        provision::TestFramework::Pest,
        None,
        &mut report,
    )
    .expect("create Laravel");

    assert!(target.join("artisan").is_file());
    assert!(target.join("vendor/autoload.php").is_file());
    assert!(target.join("database/database.sqlite").is_file());
    let env = fs::read_to_string(target.join(".env")).expect("read .env");
    assert!(env.contains("DB_CONNECTION=sqlite"), "{env}");
    assert!(env.contains("APP_URL=http://localhost:8124"), "{env}");
    assert!(
        !env.lines()
            .any(|line| line.starts_with("APP_KEY=") && line.trim() == "APP_KEY="),
        "the application key was generated"
    );

    // Serve the real project with a fake nginx. This exercises the actual PHP router and the
    // vhost generation; only nginx itself is stubbed because CI has no package manager.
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
    nginx_settings.port = 8098;
    nginx_settings.autostart = false;
    config.save(&paths).expect("save config");

    let (conite, _events) = Conite::open_at(paths.clone());
    let site = conite
        .add_site_with_port(&target, 8124)
        .expect("register site");
    provision::set_app_url(&target, &site.local_url(8098)).expect("set the final URL");
    let url = conite.serve_site_blocking(site.id).expect("serve the site");
    assert_eq!(url, "http://hello-laravel.localhost:8098");
    let env = fs::read_to_string(target.join(".env")).expect("read final .env");
    assert!(
        env.contains("APP_URL=http://hello-laravel.localhost:8098"),
        "the final .localhost URL is written: {env}"
    );
    let vhost = conite
        .paths()
        .service_data(ServiceKind::Nginx)
        .join("nginx/sites")
        .join(format!("site-{}.conf", site.id));
    let vhost_text = fs::read_to_string(&vhost).expect("vhost");
    let php_port = vhost_text
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("proxy_pass http://127.0.0.1:")
                .and_then(|rest| rest.strip_suffix(';'))
                .and_then(|port| port.parse::<u16>().ok())
        })
        .expect("proxy_pass port");
    let mut response = ureq::get(&format!("http://127.0.0.1:{php_port}/"))
        .call()
        .expect("GET the Laravel welcome page");
    let body = response
        .body_mut()
        .read_to_string()
        .expect("read the welcome page");
    assert!(
        body.to_lowercase().contains("laravel"),
        "the real Laravel page is served: {body}"
    );

    conite.stop_site(site.id);
    conite.shutdown();
    let _ = fs::remove_dir_all(root);
}
