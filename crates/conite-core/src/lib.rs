//! Conite's engine and domain model.
//!
//! The crate is UI-free: it owns configuration, site detection and the service processes,
//! and reports changes over a channel so any front end can drive it.

mod archive;
pub mod catalog;
pub mod config;
pub mod detect;
pub mod engine;
pub mod framework;
pub mod herd;
pub mod install;
pub mod logs;
pub mod paths;
mod process;
pub mod provision;
pub mod resources;
pub mod runtime;
pub mod service;
pub mod update;

pub use config::{Appearance, Config, DomainMode, ServiceSettings, Settings, Site, WebServer};
pub use engine::{Conite, CoreEvent, ServiceSnapshot, ServiceStatus};
pub use framework::{Detection, Framework, detect};
pub use install::{InstallMethod, InstallPlan, InstallState, plan as install_plan};
pub use logs::{LogLine, Stream};
pub use paths::Paths;
pub use provision::{
    ProjectEvent, ProjectKind, ProjectOutcome, ProjectRequest, ProjectTemplate, TestFramework,
};
pub use resources::{ResourceSnapshot, ServiceResource};
pub use runtime::{RuntimeInfo, RuntimeKind, probe_runtimes, probe_runtimes_at};
pub use service::{Category, ServiceKind};
pub use update::UpdateInfo;
