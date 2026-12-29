use crate::error::{DevPanelError, Result};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Directed acyclic graph describing service startup/shutdown dependencies.
#[derive(Debug, Clone)]
pub struct DependencyPlan {
    /// Waves of service IDs that can start concurrently once earlier waves succeed.
    pub startup_waves: Vec<Vec<String>>,
    /// Flat topological order (dependencies first).
    pub startup_order: Vec<String>,
    /// Reverse topological order (dependents stopped first).
    pub shutdown_order: Vec<String>,
}

/// Computes startup waves and detects cycles across `targets` and their transitive dependencies.
///
/// `deps_map` maps `service_id -> list of prerequisite service_ids`.
pub fn build_dependency_plan(
    targets: &[String],
    deps_map: &BTreeMap<String, Vec<String>>,
) -> Result<DependencyPlan> {
    // 1. Collect transitive closure of nodes starting from targets.
    let mut nodes = BTreeSet::new();
    let mut stack: Vec<String> = targets.to_vec();
    while let Some(id) = stack.pop() {
        if nodes.insert(id.clone())
            && let Some(deps) = deps_map.get(&id)
        {
            for dep in deps {
                if !nodes.contains(dep) {
                    stack.push(dep.clone());
                }
            }
        }
    }

    // 2. Build in-degree table and reverse adjacency (dep -> dependents).
    let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for node in &nodes {
        in_degree.entry(node.clone()).or_insert(0);
        if let Some(deps) = deps_map.get(node) {
            let unique_deps: BTreeSet<&String> =
                deps.iter().filter(|d| nodes.contains(*d)).collect();
            in_degree.insert(node.clone(), unique_deps.len());
            for dep in unique_deps {
                dependents
                    .entry(dep.clone())
                    .or_default()
                    .push(node.clone());
            }
        }
    }

    // 3. Kahn's algorithm grouped by wave for clean parallel startup ordering.
    let mut ready: VecDeque<String> = in_degree
        .iter()
        .filter(|(_, deg)| **deg == 0)
        .map(|(id, _)| id.clone())
        .collect();

    let mut startup_waves = Vec::new();
    let mut startup_order = Vec::new();
    let mut processed = 0usize;

    while !ready.is_empty() {
        let mut wave: Vec<String> = ready.drain(..).collect();
        wave.sort();
        for node in &wave {
            processed += 1;
            startup_order.push(node.clone());
            if let Some(children) = dependents.get(node) {
                for child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            ready.push_back(child.clone());
                        }
                    }
                }
            }
        }
        startup_waves.push(wave);
    }

    if processed < nodes.len() {
        let cycle = find_cycle(&nodes, deps_map);
        return Err(DevPanelError::DependencyCycle(cycle));
    }

    let mut shutdown_order = startup_order.clone();
    shutdown_order.reverse();

    Ok(DependencyPlan {
        startup_waves,
        startup_order,
        shutdown_order,
    })
}

/// Returns all transitive dependents of `failed_id` that must be marked blocked.
pub fn transitive_dependents(
    failed_id: &str,
    deps_map: &BTreeMap<String, Vec<String>>,
) -> BTreeSet<String> {
    let mut rev: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (svc, deps) in deps_map {
        for dep in deps {
            rev.entry(dep.clone()).or_default().push(svc.clone());
        }
    }
    let mut blocked = BTreeSet::new();
    let mut queue = vec![failed_id.to_string()];
    while let Some(cur) = queue.pop() {
        if let Some(children) = rev.get(&cur) {
            for child in children {
                if blocked.insert(child.clone()) {
                    queue.push(child.clone());
                }
            }
        }
    }
    blocked
}

fn find_cycle(nodes: &BTreeSet<String>, deps_map: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Color {
        White,
        Gray,
        Black,
    }
    let mut color: BTreeMap<String, Color> =
        nodes.iter().map(|n| (n.clone(), Color::White)).collect();
    let mut path = Vec::new();

    fn dfs(
        node: &str,
        deps_map: &BTreeMap<String, Vec<String>>,
        color: &mut BTreeMap<String, Color>,
        path: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        color.insert(node.to_string(), Color::Gray);
        path.push(node.to_string());
        if let Some(deps) = deps_map.get(node) {
            for dep in deps {
                match color.get(dep).copied() {
                    Some(Color::Gray) => {
                        let start = path.iter().position(|p| p == dep).unwrap_or(0);
                        let mut cycle = path[start..].to_vec();
                        cycle.push(dep.clone());
                        return Some(cycle);
                    }
                    Some(Color::White) => {
                        if let Some(c) = dfs(dep, deps_map, color, path) {
                            return Some(c);
                        }
                    }
                    _ => {}
                }
            }
        }
        path.pop();
        color.insert(node.to_string(), Color::Black);
        None
    }

    for n in nodes {
        if color.get(n) == Some(&Color::White)
            && let Some(cycle) = dfs(n, deps_map, &mut color, &mut path)
        {
            return cycle;
        }
    }
    nodes.iter().cloned().collect()
}
