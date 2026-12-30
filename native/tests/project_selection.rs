use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};
use strata_native::project::{remember_map, resolve, startup_map};

#[test]
fn remembered_project_map_survives_a_move_and_stays_separate_from_legacy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("original");
    let map = root.join("maps/Моя карта.strata");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    std::fs::write(&map, b"saved map").unwrap();
    let legacy = dir.path().join("legacy.strata");
    std::fs::write(&legacy, b"legacy").unwrap();
    assert_eq!(
        startup_map(Some(&root), Some(&legacy)).unwrap(),
        Some(legacy.clone())
    );
    remember_map(&root, &map).unwrap();
    let state = std::fs::read_to_string(root.join(".strata-workspace.json")).unwrap();
    assert!(!state.contains(root.to_str().unwrap()));
    let moved = dir.path().join("moved");
    std::fs::rename(root, &moved).unwrap();
    assert_eq!(
        startup_map(Some(&moved), Some(&legacy)).unwrap(),
        Some(moved.join("maps/Моя карта.strata").canonicalize().unwrap())
    );
    std::fs::remove_file(moved.join("maps/Моя карта.strata")).unwrap();
    assert!(startup_map(Some(&moved), Some(&legacy)).is_err());
}

#[test]
fn failed_map_publication_keeps_the_last_good_reference() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.strata");
    std::fs::write(&first, b"saved map").unwrap();
    remember_map(dir.path(), &first).unwrap();
    let before = std::fs::read(dir.path().join(".strata-workspace.json")).unwrap();
    assert!(remember_map(dir.path(), &dir.path().join("missing.strata")).is_err());
    assert_eq!(
        std::fs::read(dir.path().join(".strata-workspace.json")).unwrap(),
        before
    );
    std::fs::write(dir.path().join(".strata-workspace.json"), b"{broken").unwrap();
    assert!(startup_map(Some(dir.path()), None).is_err());
}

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
