//! Live CPU and memory accounting for the services Conite supervises.
//!
//! The supervisor already knows each service's root pid. A service such as PostgreSQL, Apache
//! or Nginx has a small process tree, so the totals include every descendant, not just the
//! process Conite launched.

use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::service::ServiceKind;

#[derive(Clone, Debug, PartialEq)]
pub struct ServiceResource {
    pub kind: ServiceKind,
    /// Combined CPU use in percent. Can exceed 100 on a multi-core machine.
    pub cpu: f32,
    /// Resident memory of the whole process tree, in bytes.
    pub memory: u64,
    pub processes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceSnapshot {
    pub services: Vec<ServiceResource>,
    pub system_memory_total: u64,
    pub system_memory_used: u64,
    pub system_cpu: f32,
}

impl Default for ResourceSnapshot {
    fn default() -> ResourceSnapshot {
        ResourceSnapshot {
            services: Vec::new(),
            system_memory_total: 0,
            system_memory_used: 0,
            system_cpu: 0.0,
        }
    }
}

/// Refresh the sampler and read the current totals for each running service.
pub(crate) fn sample(system: &mut System, services: &[(ServiceKind, u32)]) -> ResourceSnapshot {
    system.refresh_processes(ProcessesToUpdate::All, true);
    system.refresh_memory();
    system.refresh_cpu_usage();

    let mut resources = Vec::with_capacity(services.len());
    for (kind, pid) in services {
        let root = Pid::from_u32(*pid);
        let mut cpu = 0.0;
        let mut memory = 0;
        let mut processes = 0;
        for (pid, process) in system.processes() {
            if belongs_to(system, *pid, root) {
                cpu += process.cpu_usage();
                memory += process.memory();
                processes += 1;
            }
        }
        resources.push(ServiceResource {
            kind: *kind,
            cpu,
            memory,
            processes,
        });
    }

    ResourceSnapshot {
        services: resources,
        system_memory_total: system.total_memory(),
        system_memory_used: system.used_memory(),
        system_cpu: system.global_cpu_usage(),
    }
}

/// Walk parent links until the service's root pid is reached. The depth limit protects against
/// a malformed process table (and PID reuse while the snapshot is being read).
fn belongs_to(system: &System, mut current: Pid, root: Pid) -> bool {
    for _ in 0..64 {
        if current == root {
            return true;
        }
        let Some(process) = system.process(current) else {
            return false;
        };
        let Some(parent) = process.parent() else {
            return false;
        };
        if parent == current {
            return false;
        }
        current = parent;
    }
    false
}
