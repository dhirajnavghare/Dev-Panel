pub mod dag;
pub mod docker;
pub mod launchd;
pub mod ports;
pub mod probes;

pub use dag::{DependencyPlan, build_dependency_plan, transitive_dependents};
pub use docker::{DockerProvider, DockerRuntimeInfo, DockerStatusReport, detect_docker_status};
pub use launchd::{
    SystemServiceState, SystemServiceStatus, discover_system_services, inspect_system_service,
    query_launchctl_snapshot, restart_system_service, start_system_service, stop_system_service,
};
pub use ports::{
    ConflictResolution, DynamicPortPlan, IpFamily, PortAvailability, PortListener, TransportProto,
    build_dynamic_port_plan, check_port_availability, discover_listening_ports,
    find_next_free_port, find_next_free_port_avoiding, rewrite_probe_port, rewrite_url_port,
    stop_conflicting_owned_process, supports_dynamic_port,
};
pub use probes::{ProbeOutcome, run_probe_once, wait_until_ready};
