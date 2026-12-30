//! Startup-only project selection shared by game and editor hosts.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MapState {
    version: u32,
    map: PathBuf,
}

pub fn default_map(root: Option<&Path>) -> PathBuf {
    root.map_or_else(crate::save::default_path, |p| p.join("maps/world.strata"))
}

/// Read once at startup. An invalid remembered map is never silently replaced
/// by a freshly generated world, which could then overwrite the user's work.
pub fn startup_map(root: Option<&Path>, legacy: Option<&Path>) -> Result<Option<PathBuf>> {
    if let Some(root) = root {
        let state_path = root.join(".strata-workspace.json");
        if state_path.try_exists()? {
            let mut bytes = Vec::new();
            std::fs::File::open(&state_path)?
                .take(65537)
                .read_to_end(&mut bytes)?;
            anyhow::ensure!(bytes.len() <= 65536, "project map reference is too large");
            let state: MapState = serde_json::from_slice(&bytes)
                .with_context(|| format!("invalid map reference {}", state_path.display()))?;
            anyhow::ensure!(
                state.version == 1 && !state.map.as_os_str().is_empty(),
                "invalid project map reference"
            );
            let path = root.join(state.map);
            anyhow::ensure!(path.is_file(), "project map is missing: {}", path.display());
            return Ok(Some(path.canonicalize()?));
        }
        let path = default_map(Some(root));
        if path.try_exists()? {
            anyhow::ensure!(
                path.is_file(),
                "project map is not a file: {}",
                path.display()
            );
            return Ok(Some(path.canonicalize()?));
        }
    }
    Ok(legacy.filter(|p| p.is_file()).map(Path::to_path_buf))
}

/// Called by the storage worker only after a complete map write/open succeeds.
/// Internal paths stay relative so the entire project can be moved to another Mac.
pub fn remember_map(root: &Path, map: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let map = map.canonicalize()?;
    anyhow::ensure!(map.is_file(), "cannot remember a missing map");
    let state = MapState {
        version: 1,
        map: map.strip_prefix(&root).unwrap_or(&map).to_path_buf(),
    };
    let mut file = tempfile::NamedTempFile::new_in(&root)?;
    file.write_all(&serde_json::to_vec_pretty(&state)?)?;
    file.as_file().sync_all()?;
    file.persist(root.join(".strata-workspace.json"))?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    game_dir: PathBuf,
}

fn package(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("cannot open game project {}", path.display()))?;
    if !path.join("game.json").is_file() {
        bail!("game project {} has no game.json", path.display());
    }
    Ok(path)
}

/// Explicit choices never silently fall back to another package. A bundle link
/// is relative to Resources, so two portable apps can point to one sibling Game.
pub fn resolve(
    args: &[OsString],
    environment: Option<&Path>,
    cwd: &Path,
    executable: &Path,
) -> Result<Option<PathBuf>> {
    let mut explicit = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--project" || args[i] == "--game-dir" {
            if explicit.is_some() {
                bail!("specify --project or --game-dir only once");
            }
            i += 1;
            let value = args
                .get(i)
                .context("--project/--game-dir requires a directory")?;
            if value.is_empty() || value.to_string_lossy().starts_with("--") {
                bail!("--project/--game-dir requires a directory");
            }
            explicit = Some(PathBuf::from(value));
        }
        i += 1;
    }
    if let Some(path) = explicit.as_deref().or(environment) {
        return package(path).map(Some);
    }
    let resources = executable
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("Resources"));
    if let Some(resources) = resources.as_deref() {
        let link = resources.join("strata-project.json");
        if link.exists() {
            let link_data: Link = serde_json::from_slice(&std::fs::read(&link)?)
                .with_context(|| format!("invalid project link {}", link.display()))?;
            return package(&resources.join(link_data.game_dir)).map(Some);
        }
    }
    for path in [cwd.join("games/strata"), cwd.join("../games/strata")]
        .into_iter()
        .chain(resources.map(|p| p.join("games/strata")))
    {
        if path.join("game.json").is_file() {
            return package(&path).map(Some);
        }
    }
    Ok(None)
}

pub fn discover() -> Result<Option<PathBuf>> {
    resolve(
        &std::env::args_os().collect::<Vec<_>>(),
        std::env::var_os("STRATA_GAME_DIR")
            .as_deref()
            .map(Path::new),
        &std::env::current_dir()?,
        &std::env::current_exe()?,
    )
}
