//! The five services Conite can run and what each needs.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceKind {
    Mysql,
    Postgres,
    Redis,
    Nginx,
    Apache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Database,
    Cache,
    Web,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Database => "Databases",
            Category::Cache => "Cache",
            Category::Web => "Web servers",
        }
    }
}

pub struct ServiceMeta {
    pub kind: ServiceKind,
    pub name: &'static str,
    pub tagline: &'static str,
    pub description: &'static str,
    pub default_port: u16,
    pub category: Category,
    /// Executable names, in resolution order.
    pub binaries: &'static [&'static str],
    pub docs: &'static str,
}

pub const MYSQL: ServiceMeta = ServiceMeta {
    kind: ServiceKind::Mysql,
    name: "MySQL",
    tagline: "Relational database",
    description: "The database most Laravel installs expect, with MariaDB accepted as a drop-in engine.",
    default_port: 3306,
    category: Category::Database,
    binaries: &["mysqld", "mariadbd"],
    docs: "https://mariadb.org/download/",
};

pub const POSTGRES: ServiceMeta = ServiceMeta {
    kind: ServiceKind::Postgres,
    name: "PostgreSQL",
    tagline: "Relational database",
    description: "The default database for Rails, Phoenix and Django projects.",
    default_port: 5432,
    category: Category::Database,
    binaries: &["postgres"],
    docs: "https://www.postgresql.org/download/",
};

pub const REDIS: ServiceMeta = ServiceMeta {
    kind: ServiceKind::Redis,
    name: "Redis",
    tagline: "In-memory cache",
    description: "Cache, queues and sessions for every framework Conite supports.",
    default_port: 6379,
    category: Category::Cache,
    binaries: &["redis-server"],
    docs: "https://redis.io/downloads/",
};

pub const NGINX: ServiceMeta = ServiceMeta {
    kind: ServiceKind::Nginx,
    name: "Nginx",
    tagline: "Web server",
    description: "Conite's default front end: fast static serving and clean per-site virtual hosts.",
    default_port: 80,
    category: Category::Web,
    binaries: &["nginx"],
    docs: "https://nginx.org/en/download.html",
};

pub const APACHE: ServiceMeta = ServiceMeta {
    kind: ServiceKind::Apache,
    name: "Apache",
    tagline: "Web server",
    description: "An alternative front end for .htaccess-heavy projects and Apache-specific rewrites.",
    default_port: 8080,
    category: Category::Web,
    binaries: &["httpd", "apache2"],
    docs: "https://httpd.apache.org/download.cgi",
};

impl ServiceKind {
    pub const ALL: [ServiceKind; 5] = [
        ServiceKind::Mysql,
        ServiceKind::Postgres,
        ServiceKind::Redis,
        ServiceKind::Nginx,
        ServiceKind::Apache,
    ];

    pub fn meta(self) -> &'static ServiceMeta {
        match self {
            ServiceKind::Mysql => &MYSQL,
            ServiceKind::Postgres => &POSTGRES,
            ServiceKind::Redis => &REDIS,
            ServiceKind::Nginx => &NGINX,
            ServiceKind::Apache => &APACHE,
        }
    }

    pub fn name(self) -> &'static str {
        self.meta().name
    }

    pub fn slug(self) -> &'static str {
        match self {
            ServiceKind::Mysql => "mysql",
            ServiceKind::Postgres => "postgres",
            ServiceKind::Redis => "redis",
            ServiceKind::Nginx => "nginx",
            ServiceKind::Apache => "apache",
        }
    }

    pub fn category(self) -> Category {
        self.meta().category
    }

    pub fn default_port(self) -> u16 {
        self.meta().default_port
    }

    pub fn binaries(self) -> &'static [&'static str] {
        self.meta().binaries
    }

    /// True for engines that need a data directory initialized before the first start.
    pub fn needs_init(self) -> bool {
        matches!(self, ServiceKind::Mysql | ServiceKind::Postgres)
    }

    pub fn is_web(self) -> bool {
        self.category() == Category::Web
    }

    pub fn is_database(self) -> bool {
        self.category() == Category::Database
    }

    pub fn docs(self) -> &'static str {
        self.meta().docs
    }
}

/// Install commands shown when no binary is found. The first element is the package manager,
/// the second the command to run.
pub fn install_commands(kind: ServiceKind) -> Vec<(&'static str, &'static str)> {
    #[cfg(target_os = "linux")]
    {
        let arch = match kind {
            ServiceKind::Mysql => "sudo pacman -S mariadb",
            ServiceKind::Postgres => "sudo pacman -S postgresql",
            ServiceKind::Redis => "sudo pacman -S redis",
            ServiceKind::Nginx => "sudo pacman -S nginx",
            ServiceKind::Apache => "sudo pacman -S apache",
        };
        let debian = match kind {
            ServiceKind::Mysql => "sudo apt install mysql-server",
            ServiceKind::Postgres => "sudo apt install postgresql",
            ServiceKind::Redis => "sudo apt install redis-server",
            ServiceKind::Nginx => "sudo apt install nginx",
            ServiceKind::Apache => "sudo apt install apache2",
        };
        let fedora = match kind {
            ServiceKind::Mysql => "sudo dnf install community-mysql-server",
            ServiceKind::Postgres => "sudo dnf install postgresql-server",
            ServiceKind::Redis => "sudo dnf install redis",
            ServiceKind::Nginx => "sudo dnf install nginx",
            ServiceKind::Apache => "sudo dnf install httpd",
        };
        vec![
            ("Arch Linux", arch),
            ("Debian / Ubuntu", debian),
            ("Fedora", fedora),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        let brew = match kind {
            ServiceKind::Mysql => "brew install mysql",
            ServiceKind::Postgres => "brew install postgresql@17",
            ServiceKind::Redis => "brew install redis",
            ServiceKind::Nginx => "brew install nginx",
            ServiceKind::Apache => "brew install httpd",
        };
        vec![("Homebrew", brew)]
    }
    #[cfg(target_os = "windows")]
    {
        let winget = match kind {
            ServiceKind::Mysql => "winget install Oracle.MySQL",
            ServiceKind::Postgres => "winget install PostgreSQL.PostgreSQL.17",
            ServiceKind::Redis => "winget install Redis.Redis",
            ServiceKind::Nginx => "winget install nginx.nginx",
            ServiceKind::Apache => "winget install ApacheLounge.httpd",
        };
        vec![("winget", winget)]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        vec![(
            "Download",
            "Install the service from the vendor and point Conite at its binary.",
        )]
    }
}
