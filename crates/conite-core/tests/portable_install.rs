//! Downloading an official portable archive, extracting it, and selecting its binary.

#![cfg(unix)]

use std::fs;
use std::io::{Cursor, Read as _, Write as _};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use conite_core::{Conite, InstallMethod, InstallPlan, Paths, ServiceKind, install::DownloadSpec};

fn temp_paths(name: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!("conite-portable-{name}-{}", std::process::id()));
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

fn serve(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address");
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(header.as_bytes()).expect("header");
        stream.write_all(&body).expect("body");
    });
    (format!("http://{address}/archive.zip"), handle)
}

fn fake_zip() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
    writer
        .start_file("nginx-1.27.3/nginx", options)
        .expect("zip entry");
    writer.write_all(b"#!/bin/sh\nexit 0\n").expect("zip body");
    writer.finish().expect("finish zip").into_inner()
}

#[test]
fn a_downloaded_portable_archive_is_extracted_and_selected() {
    let (root, paths) = temp_paths("nginx");
    let (url, server) = serve(fake_zip());
    let plan = InstallPlan {
        manager: "Official build".to_owned(),
        packages: vec!["1.27.3".to_owned()],
        command: Vec::new(),
        display: url.clone(),
        method: InstallMethod::Download,
        admin: false,
        note: "test download".to_owned(),
        download: Some(DownloadSpec {
            url,
            version: "1.27.3".to_owned(),
            file: "nginx-1.27.3.zip".to_owned(),
        }),
    };

    let (conite, _events) = Conite::open_at(paths.clone());
    conite
        .install_with_plan(ServiceKind::Nginx, plan)
        .expect("start the download install");
    wait_for(
        || conite.install_state(ServiceKind::Nginx).done(),
        "the download install to finish",
    );
    server.join().expect("server");

    let snapshot = conite
        .snapshot()
        .into_iter()
        .find(|service| service.kind == ServiceKind::Nginx)
        .expect("nginx snapshot");
    let binary = snapshot.binary.expect("the managed binary was selected");
    assert!(binary.is_file(), "the extracted binary exists: {binary:?}");
    assert!(
        binary.ends_with("nginx-1.27.3/nginx-1.27.3/nginx"),
        "the managed layout is preserved: {binary:?}"
    );
    assert_eq!(
        fs::read(&binary).expect("binary contents"),
        b"#!/bin/sh\nexit 0\n"
    );

    let _ = fs::remove_dir_all(root);
}
