//! Exercise the actual project policy against deliberately invalid consumer code.
use arch::ast::WorkspaceScanner;
use arch::domain::manifest::Manifest;
use arch::rules::{ArchitectureEngine, CheckFilter};
use std::fs;

#[test]
fn climate_cannot_bypass_world_composition() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let policy = root.join("architecture.toml");
    fs::write(&policy, include_str!("../../../architecture.toml")).unwrap();
    let manifest = Manifest::load(&policy).unwrap();
    let package = root.join("python/src/atlas/generation/copperhead");
    for (file, code) in [
        (
            "catalogues/magic/fire.py",
            "from atlas.generation.copperhead.processes.climate import solve\n",
        ),
        (
            "processes/climate/__init__.py",
            "def solve(state): return state.surface.ask(HEAT)\n",
        ),
        (
            "processes/climate/direct.py",
            "from atlas.generation.copperhead.catalogues.magic.fire import warming_c\n",
        ),
        (
            "processes/climate/raw.py",
            "def solve(state): return state.geology.magic.fire\n",
        ),
        (
            "processes/climate/lookup.py",
            "def solve(state): return state.surface.scalar('fire.warming')\n",
        ),
        (
            "processes/climate/point.py",
            "def solve(state): return state.state_at(10, 20)['fire.energy']\n",
        ),
        (
            "processes/climate/private.py",
            "def solve(state): return state._native_fields['fire.energy']()\n",
        ),
        (
            "processes/climate/provider.py",
            "from atlas.generation.copperhead.catalogues.magic.fields import Pressure as Force\n",
        ),
        (
            "processes/climate/aggregate.py",
            "def solve(s): return sum(s.answers(HEAT).values())\n",
        ),
    ] {
        let path = package.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, code).unwrap();
    }
    let graph = WorkspaceScanner::from_manifest(&manifest)
        .scan(root, &manifest)
        .unwrap();
    let report = ArchitectureEngine::new()
        .check(root, &policy, &manifest, &graph, CheckFilter::default())
        .unwrap();
    for (file, rule) in [
        ("direct.py", "ARCH-DEP"),
        ("fire.py", "ARCH-DEP"),
        ("raw.py", "ARCH-CLIMATE-INPUTS"),
        ("lookup.py", "ARCH-CLIMATE-INPUTS"),
        ("point.py", "ARCH-CLIMATE-INPUTS"),
        ("private.py", "ARCH-CLIMATE-INPUTS"),
        ("provider.py", "ARCH-CLIMATE-INPUTS"),
        ("aggregate.py", "ARCH-CLIMATE-INPUTS"),
    ] {
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.file.ends_with(file) && v.rule_id == rule),
            "missing {rule} for {file}"
        );
    }
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.file.ends_with("__init__.py")
                && matches!(v.rule_id.as_str(), "ARCH-CLIMATE-INPUTS" | "ARCH-DEP"))
    );
}

#[test]
fn changed_check_catches_raw_access_inside_a_new_package() {
    use std::process::Command;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assert!(
        Command::new("git")
            .current_dir(root)
            .args(["init", "--quiet"])
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        root.join("architecture.toml"),
        include_str!("../../../architecture.toml"),
    )
    .unwrap();
    let package = root.join("python/src/atlas/generation/copperhead/processes/climate/new");
    fs::create_dir_all(&package).unwrap();
    fs::write(
        package.join("consumer.py"),
        "def solve(state): return state.geology.magic.fire\n",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_arch"))
        .current_dir(root)
        .args(["check", "--changed", "--json"])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(
        report.contains("ARCH-CLIMATE-INPUTS") && report.contains("consumer.py"),
        "new package escaped the changed-file scan: {report} {}",
        String::from_utf8_lossy(&result.stderr)
    );
}
