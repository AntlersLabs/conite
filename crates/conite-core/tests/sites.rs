//! Framework detection and the site registry, without touching a real project.

use std::fs;
use std::path::{Path, PathBuf};

use conite_core::{Config, Conite, Framework, Paths, detect};

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("conite-sites-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("temp root");
    root
}

fn paths(root: &Path) -> Paths {
    let paths = Paths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        logs_dir: root.join("data/logs"),
        bin_dir: root.join("data/bin"),
        run_dir: root.join("data/run"),
        config_file: root.join("config/conite.json"),
    };
    paths.ensure().expect("paths");
    Config::default().save(&paths).expect("config");
    paths
}

fn project(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).expect("project dir");
    dir
}

#[test]
fn recognises_the_four_frameworks() {
    let root = temp_root("detect");

    let laravel = project(&root, "acme");
    fs::write(
        laravel.join("composer.json"),
        r#"{"require":{"laravel/framework":"^12.0"}}"#,
    )
    .unwrap();
    fs::write(laravel.join("artisan"), "").unwrap();
    let found = detect(&laravel);
    assert_eq!(found.framework, Framework::Laravel);
    assert_eq!(found.version.as_deref(), Some("12.0"));

    let rails = project(&root, "shop");
    fs::write(
        rails.join("Gemfile"),
        "source 'https://rubygems.org'\ngem \"rails\", \"~> 8.0\"\n",
    )
    .unwrap();
    let found = detect(&rails);
    assert_eq!(found.framework, Framework::Rails);
    assert_eq!(found.version.as_deref(), Some("8.0"));

    let phoenix = project(&root, "chat");
    fs::write(
        phoenix.join("mix.exs"),
        "defp deps do\n  [{:phoenix, \"~> 1.7\"}, {:phoenix_html, \"~> 4.0\"}]\nend\n",
    )
    .unwrap();
    let found = detect(&phoenix);
    assert_eq!(found.framework, Framework::Phoenix);
    assert_eq!(found.version.as_deref(), Some("1.7"));

    let django = project(&root, "dash");
    fs::write(django.join("manage.py"), "").unwrap();
    fs::write(django.join("requirements.txt"), "Django==5.1.2\n").unwrap();
    let found = detect(&django);
    assert_eq!(found.framework, Framework::Django);
    assert_eq!(found.version.as_deref(), Some("5.1"));

    assert_eq!(
        detect(&project(&root, "plain")).framework,
        Framework::Unknown
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn adds_lists_and_removes_sites() {
    let root = temp_root("registry");
    let paths = paths(&root);
    let (conite, _events) = Conite::open_at(paths);

    let laravel = project(&root, "acme-api");
    fs::write(
        laravel.join("composer.json"),
        r#"{"require":{"laravel/framework":"^12.0"}}"#,
    )
    .unwrap();
    fs::write(laravel.join("artisan"), "").unwrap();

    let site = conite.add_site(&laravel).expect("add laravel site");
    assert_eq!(site.name, "acme-api");
    assert_eq!(site.domain, "acme-api.localhost");
    assert_eq!(site.framework, Framework::Laravel);
    assert_eq!(conite.sites().len(), 1);

    let duplicate = conite.add_site(&laravel).expect_err("duplicate is refused");
    assert!(
        duplicate.contains("already"),
        "duplicate message: {duplicate}"
    );

    conite.remove_site(site.id);
    assert!(conite.sites().is_empty());

    let _ = fs::remove_dir_all(root);
}
