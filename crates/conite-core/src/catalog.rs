//! Pinned official service builds that Conite downloads and manages itself.
//!
//! These are the portable archives the vendors publish, not package-manager installs. They need
//! no administrator password and land under Conite's managed bin folder, which is what makes the
//! first Start behave like Laragon's bundled engines.
//!
//! Windows is the platform with a mature set of portable vendor archives. Linux and macOS keep
//! using their package managers, whose packages are already portable enough and better integrated
//! with the host (service accounts, shared libraries, security updates).

use crate::service::ServiceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortableRelease {
    pub version: &'static str,
    pub url: &'static str,
    /// The archive's file name; used for the download and the managed folder.
    pub file: &'static str,
}

#[cfg(windows)]
pub fn portable(kind: ServiceKind) -> Option<PortableRelease> {
    Some(match kind {
        ServiceKind::Mysql => PortableRelease {
            version: "8.4.3",
            file: "mysql-8.4.3-winx64.zip",
            url: "https://cdn.mysql.com/archives/mysql-8.4/mysql-8.4.3-winx64.zip",
        },
        ServiceKind::Postgres => PortableRelease {
            version: "17.2-1",
            file: "postgresql-17.2-1-windows-x64-binaries.zip",
            url: "https://get.enterprisedb.com/postgresql/postgresql-17.2-1-windows-x64-binaries.zip",
        },
        ServiceKind::Redis => PortableRelease {
            version: "5.0.14.1",
            file: "Redis-x64-5.0.14.1.zip",
            url: "https://github.com/tporadowski/redis/releases/download/v5.0.14.1/Redis-x64-5.0.14.1.zip",
        },
        ServiceKind::Nginx => PortableRelease {
            version: "1.27.3",
            file: "nginx-1.27.3.zip",
            url: "https://nginx.org/download/nginx-1.27.3.zip",
        },
        ServiceKind::Apache => PortableRelease {
            version: "2.4.71",
            file: "httpd-2.4.71-261112-Win64-VS18.zip",
            url: "https://www.apachelounge.com/download/VS18/binaries/httpd-2.4.71-261112-Win64-VS18.zip",
        },
    })
}

#[cfg(not(windows))]
pub fn portable(_kind: ServiceKind) -> Option<PortableRelease> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn every_service_has_a_pinned_official_archive() {
        for kind in ServiceKind::ALL {
            let release = portable(kind).expect("a portable release");
            assert!(!release.version.is_empty());
            assert!(release.url.starts_with("https://"));
            assert!(release.file.ends_with(".zip"));
            assert!(release.url.ends_with(release.file));
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn package_managers_remain_the_linux_and_macos_path() {
        for kind in ServiceKind::ALL {
            assert!(portable(kind).is_none());
        }
    }
}
