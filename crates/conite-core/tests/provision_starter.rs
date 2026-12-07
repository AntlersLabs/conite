//! A real React/Inertia starter kit: managed PHP + Node, Laravel installer, npm build.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use conite_core::Paths;
use conite_core::provision::{self, ProjectTemplate, TestFramework};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-starter-{name}-{}", std::process::id()));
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
#[ignore = "network: downloads PHP, Node, Composer and a React starter kit"]
fn creates_a_react_inertia_project() {
    let started = Instant::now();
    let (root, paths) = temp_paths("react");
    let mut report = |label: &str, percent: Option<f32>| {
        eprintln!(
            "{label} {}",
            percent
                .map(|p| format!("{:.0}%", p * 100.0))
                .unwrap_or_default()
        );
    };

    let php = provision::ensure_php(&paths, &mut report).expect("download PHP");
    let composer =
        provision::ensure_composer(&paths, &php, &mut report).expect("download Composer");
    let node = provision::ensure_node(&paths, &mut report).expect("download Node");
    assert!(node.node.is_file(), "managed node exists: {:?}", node.node);
    assert!(node.npm_cli.is_file(), "npm CLI exists: {:?}", node.npm_cli);

    let target = root.join("react-app");
    provision::create_laravel(
        &paths,
        &php,
        &composer,
        &target,
        "React App",
        "http://react-app.localhost:8080",
        ProjectTemplate::React,
        TestFramework::Pest,
        Some(&node),
        &mut report,
    )
    .expect("create React starter kit");

    let package = fs::read_to_string(target.join("package.json")).expect("package.json");
    assert!(package.contains("@inertiajs/react"), "{package}");
    assert!(package.contains("react"), "{package}");
    assert!(target.join("vendor/autoload.php").is_file());
    assert!(
        target.join("public/build/manifest.json").is_file(),
        "Vite built the frontend"
    );
    assert!(target.join("database/database.sqlite").is_file());
    eprintln!("react starter kit took {:?}", started.elapsed());
    let _ = fs::remove_dir_all(root);
}
