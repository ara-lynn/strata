use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};
use strata_native::project::resolve;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}
fn package(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(path.join("game.json"), "{}").unwrap();
    path.canonicalize().unwrap()
}
fn link(root: &Path, name: &str, target: &str) -> PathBuf {
    let contents = root.join(name).join("Contents");
    std::fs::create_dir_all(contents.join("Resources")).unwrap();
    std::fs::write(
        contents.join("Resources/strata-project.json"),
        serde_json::to_vec(&serde_json::json!({"game_dir":target})).unwrap(),
    )
    .unwrap();
    contents.join("MacOS/host")
}

#[test]
fn both_portable_apps_resolve_one_package_after_relocation() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original");
    package(&original.join("Game"));
    link(&original, "Game.app", "../../../Game");
    link(&original, "Editor.app", "../../../Game");
    let moved = dir.path().join("перенесённый проект");
    std::fs::rename(original, &moved).unwrap();
    // An unrelated cwd containing another game cannot override a bundle's project.
    package(&dir.path().join("games/strata"));
    for name in ["Game.app", "Editor.app"] {
        let exe = moved.join(name).join("Contents/MacOS/host");
        assert_eq!(
            resolve(&args(&["host"]), None, dir.path(), &exe).unwrap(),
            Some(moved.join("Game").canonicalize().unwrap())
        );
    }
}

#[test]
fn explicit_project_wins_and_invalid_choices_do_not_fall_back() {
    let dir = tempfile::tempdir().unwrap();
    let wanted = package(&dir.path().join("wanted"));
    let other = package(&dir.path().join("other"));
    let exe = link(dir.path(), "Editor.app", "missing");
    let a = vec![
        OsString::from("host"),
        OsString::from("--project"),
        wanted.clone().into_os_string(),
    ];
    assert_eq!(
        resolve(&a, Some(&other), dir.path(), &exe).unwrap(),
        Some(wanted)
    );
    assert_eq!(
        resolve(&args(&["host"]), Some(&other), dir.path(), &exe).unwrap(),
        Some(other)
    );
    assert!(resolve(&args(&["host"]), None, dir.path(), &exe).is_err());
    for bad in [
        args(&["host", "--project"]),
        args(&["host", "--game-dir", "--game-check"]),
        args(&["host", "--project", "missing"]),
        args(&["host", "--project", ".", "--game-dir", "."]),
    ] {
        assert!(resolve(&bad, None, dir.path(), &exe).is_err());
    }
}

#[test]
fn standalone_hosts_load_identical_real_game_resources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../games/strata")
        .canonicalize()
        .unwrap();
    let mut reports = Vec::new();
    for (binary, role) in [
        (env!("CARGO_BIN_EXE_strata-native"), "game"),
        (env!("CARGO_BIN_EXE_strata-editor"), "editor"),
    ] {
        let output = Command::new(binary)
            .arg("--project")
            .arg(&root)
            .arg("--game-check")
            .env_remove("STRATA_CONFIG_DIR")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report = String::from_utf8(output.stdout).unwrap();
        assert!(report.contains(&format!("HOST: {role}")));
        assert!(report.contains(&format!("PROJECT: {}", root.display())));
        reports.push(report.lines().skip(1).collect::<Vec<_>>().join("\n"));
    }
    assert_eq!(reports[0], reports[1]);
}
