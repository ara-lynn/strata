//! Startup-only project selection shared by game and editor hosts.
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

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
