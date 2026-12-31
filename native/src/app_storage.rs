use crate::App;
use anyhow::{Result, anyhow};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};
use strata_native::{
    save::{self, Snapshot},
    simulation::Simulation,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum MapAction {
    Load(PathBuf),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DraftChoice {
    Save,
    Discard,
    Cancel,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum MapRequest {
    Confirm(MapAction),
    AfterStorage(MapAction),
    Exit,
}

pub(super) enum Storage {
    Idle,
    Checkpoint(PathBuf),
    Writing {
        path: PathBuf,
        revision: u64,
        result: Receiver<Result<()>>,
    },
    Loading {
        path: PathBuf,
        result: Receiver<Result<Simulation>>,
    },
}

fn worker_result<T>(rx: &Receiver<Result<T>>) -> Option<Result<T>> {
    match rx.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(anyhow!("операция прервана"))),
    }
}

fn suggested_save_name(path: &Path, editing: bool) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("world.strata");
    if editing || !path.exists() {
        return name.to_owned();
    }

    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("world");
    let name = format!("{stem} — копия.strata");
    if !path.with_file_name(&name).exists() {
        return name;
    }
    (2..)
        .map(|number| format!("{stem} — копия {number}.strata"))
        .find(|name| !path.with_file_name(name).exists())
        .unwrap()
}

impl App {
    pub(super) fn open_project(
        &mut self,
        root: Option<PathBuf>,
        legacy: Option<&Path>,
    ) -> Result<()> {
        let path = strata_native::project::startup_map(root.as_deref(), legacy)?;
        if let Some(path) = path {
            let sim = Snapshot::read(&path)
                .and_then(Snapshot::restore)
                .map_err(|e| {
                    anyhow!(
                        "Не удалось открыть сохранённую карту {}: {e:#}",
                        path.display()
                    )
                })?;
            self.sim = sim;
            self.map_path = Some(path.clone());
            self.status = format!("Открыта карта: {}", path.display());
        }
        self.project_root = root;
        Ok(())
    }

    pub(super) fn storage_blocks_input(&self) -> bool {
        self.map_request.is_some()
            || matches!(
                self.storage,
                Storage::Checkpoint(_) | Storage::Loading { .. }
            )
    }

    fn finish_edit(&mut self) {
        self.editor.end(&mut self.sim);
        self.input = Default::default();
        self.right_down = false;
        self.ui_drag = None;
        self.pan = None;
    }

    fn open_path(&self) -> PathBuf {
        let path = self.save_destination();
        let legacy = save::legacy_path();
        if strata_native::game_data::initial().manifest.id == "strata"
            && path == save::default_path()
            && !path.exists()
            && legacy.is_file()
        {
            legacy
        } else {
            path
        }
    }

    pub(super) fn save_destination(&self) -> PathBuf {
        self.map_path.clone().unwrap_or_else(|| {
            if self.editor.enabled || crate::editor_application() {
                strata_native::project::default_map(self.project_root.as_deref())
            } else {
                save::default_path()
            }
        })
    }

    pub(super) fn map_name(&self) -> Cow<'_, str> {
        self.map_path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or(Cow::Borrowed("Новый мир"), |name| {
                name.to_string_lossy()
            })
    }

    fn file_dialog(&self, title: &str, path: &Path) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Карты STRATA", &["strata"]);
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        if let Some(directory) = path.ancestors().skip(1).find(|parent| parent.is_dir()) {
            dialog = dialog.set_directory(directory);
        }
        dialog
    }

    pub(super) fn open_file(&mut self) {
        self.finish_edit();
        if let Some(path) = self
            .file_dialog("Открыть файл", &self.open_path())
            .pick_file()
        {
            self.request_map_action(MapAction::Load(path));
        }
    }

    pub(super) fn save_as(&mut self) -> bool {
        if !matches!(self.storage, Storage::Idle) {
            self.status = "Дождитесь окончания записи карты".into();
            return false;
        }
        self.finish_edit();
        let destination = self.save_destination();
        let name = suggested_save_name(&destination, self.editor.enabled);
        let Some(mut path) = self
            .file_dialog("Сохранить как", &destination)
            .set_file_name(name)
            .set_can_create_directories(true)
            .save_file()
        else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension("strata");
            if !matches!(path.try_exists(), Ok(false)) {
                self.status = "Для замены файла укажите полное имя с расширением .strata".into();
                return false;
            }
        }
        self.start_save(path)
    }

    pub(super) fn request_map_action(&mut self, action: MapAction) {
        if let Some(studio) = &mut self.studio
            && studio.resources_dirty()
        {
            studio.pending_map = Some(action);
            if !self.editor.enabled {
                self.editor_saved_free = self.sim.free_camera;
                self.editor.enabled = true;
                self.editor.paused = true;
                self.sim.free_camera = true;
                self.input = Default::default();
            }
            return;
        }
        match &self.map_request {
            Some(MapRequest::Confirm(_) | MapRequest::Exit) => return,
            Some(MapRequest::AfterStorage(waiting))
                if action != MapAction::Close || *waiting == action =>
            {
                return;
            }
            _ => {}
        }
        self.finish_edit();
        if !matches!(self.storage, Storage::Idle) {
            self.map_request = Some(MapRequest::AfterStorage(action));
        } else if self.editor.has_unsaved_changes() {
            self.map_request = Some(MapRequest::Confirm(action));
        } else {
            self.run_map_action(action);
        }
    }

    pub(super) fn confirm_map_action(&mut self, choice: DraftChoice) {
        let Some(MapRequest::Confirm(action)) = self
            .map_request
            .take_if(|request| matches!(request, MapRequest::Confirm(_)))
        else {
            return;
        };
        match choice {
            DraftChoice::Cancel => {}
            DraftChoice::Discard => self.run_map_action(action),
            DraftChoice::Save => {
                if !self.editor.paused && !self.stop_test() {
                    return;
                }
                let saving = if self.editor.enabled {
                    self.start_save(self.save_destination())
                } else {
                    self.save_as()
                };
                if saving {
                    self.map_request = Some(MapRequest::AfterStorage(action));
                }
            }
        }
    }

    fn run_map_action(&mut self, action: MapAction) {
        match action {
            MapAction::Close => self.map_request = Some(MapRequest::Exit),
            MapAction::Load(path) => {
                let (tx, rx) = mpsc::channel();
                let project = self
                    .editor
                    .enabled
                    .then(|| self.project_root.clone())
                    .flatten();
                self.storage = Storage::Loading {
                    path: path.clone(),
                    result: rx,
                };
                self.status = "Загрузка…".into();
                std::thread::spawn(move || {
                    let result =
                        Snapshot::read(&path)
                            .and_then(Snapshot::restore)
                            .and_then(|sim| {
                                if let Some(root) = project {
                                    strata_native::project::remember_map(&root, &path)?;
                                }
                                Ok(sim)
                            });
                    let _ = tx.send(result);
                });
            }
        }
    }

    pub(super) fn start_save(&mut self, path: PathBuf) -> bool {
        if !matches!(self.storage, Storage::Idle) || self.renderer.is_none() {
            return false;
        }
        self.finish_edit();
        self.pending_test = false;
        self.upload_water_edits();
        let r = self.renderer.as_mut().unwrap();
        r.environment
            .begin_checkpoint(&r.device, &r.queue, &mut self.sim);
        self.storage = Storage::Checkpoint(path);
        self.status = "Сохранение…".into();
        true
    }

    fn capture_map(&mut self) -> Result<Option<strata_native::save::PendingSnapshot>> {
        let r = self.renderer.as_mut().unwrap();
        r.environment.collect(&r.device, &mut self.sim)?;
        if r.environment.checkpoint_ready(&self.sim) {
            Ok(Some(Snapshot::capture_deferred(&self.sim)?))
        } else {
            Ok(None)
        }
    }

    pub(super) fn poll_storage(&mut self) {
        match &self.storage {
            Storage::Idle => {}
            Storage::Checkpoint(path) => {
                let path = path.clone();
                match self.capture_map() {
                    Ok(None) => {}
                    Ok(Some(snapshot)) => {
                        self.editor.waiting = false;
                        let (tx, result) = mpsc::channel();
                        let project = self
                            .editor
                            .enabled
                            .then(|| self.project_root.clone())
                            .flatten();
                        self.storage = Storage::Writing {
                            path: path.clone(),
                            revision: self.editor.map_revision(),
                            result,
                        };
                        std::thread::spawn(move || {
                            let result = snapshot
                                .finish()
                                .and_then(|snapshot| snapshot.write(&path))
                                .and_then(|()| {
                                    if let Some(root) = project {
                                        strata_native::project::remember_map(&root, &path)?;
                                    }
                                    Ok(())
                                });
                            let _ = tx.send(result);
                        });
                    }
                    Err(error) => {
                        self.editor.waiting = false;
                        self.map_failed("Ошибка сохранения", error);
                    }
                }
            }
            Storage::Writing {
                path,
                revision,
                result,
            } => {
                if let Some(result) = worker_result(result) {
                    match result {
                        Ok(()) => {
                            self.map_path = Some(path.clone());
                            self.editor.mark_map_saved(*revision);
                            self.status = format!("Мир сохранён: {}", path.display());
                            self.storage_completed();
                        }
                        Err(error) => self.map_failed("Ошибка сохранения", error),
                    }
                }
            }
            Storage::Loading { path, result } => {
                if let Some(result) = worker_result(result) {
                    match result {
                        Ok(sim) => {
                            self.map_path = Some(path.clone());
                            self.replace_map(sim);
                            self.status = "Мир загружен".into();
                            self.storage_completed();
                        }
                        Err(error) => self.map_failed("Ошибка загрузки", error),
                    }
                }
            }
        }
    }

    fn storage_completed(&mut self) {
        self.storage = Storage::Idle;
        if let Some(MapRequest::AfterStorage(action)) = self.map_request.take() {
            self.request_map_action(action);
        }
    }

    fn map_failed(&mut self, message: &str, error: anyhow::Error) {
        self.storage = Storage::Idle;
        self.map_request = None;
        self.status = format!("{message}: {error}");
    }

    pub(super) fn replace_map(&mut self, sim: Simulation) {
        self.sim = sim;
        self.test_snapshot = None;
        self.pending_test = false;
        self.editor_region = None;
        self.seed_input = None;
        self.preview_pending = false;
        let enabled = self.editor.enabled;
        let spec = self.editor.spec.clone();
        let revision = self.editor.revision + 1;
        self.editor = Default::default();
        self.editor.enabled = enabled;
        self.editor.revision = revision;
        if let Some(studio) = &mut self.studio {
            self.editor.spec = spec;
            studio.selected_actor = None;
            studio.members.clear();
            studio.gizmo = None;
            studio.marquee = None;
            studio.transform = None;
            studio.far.reset_document();
            studio.map = None;
            self.editor.tool = if studio.mode == crate::studio_ui::Mode::Terrain {
                strata_native::editor::MapTool::Brush
            } else {
                strata_native::editor::MapTool::Place
            };
            self.editor.tab = if studio.mode == crate::studio_ui::Mode::Terrain {
                0
            } else {
                1
            };
        }
        self.editor_saved_free = self.sim.free_camera;
        if enabled {
            self.sim.free_camera = true;
        }
        self.accumulator = 0.0;
        self.renderer.as_mut().unwrap().reset_world(self.sim.tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_save_suggests_an_unused_copy_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Долина.strata");
        assert_eq!(suggested_save_name(&path, false), "Долина.strata");
        std::fs::write(&path, []).unwrap();
        assert_eq!(suggested_save_name(&path, true), "Долина.strata");
        assert_eq!(suggested_save_name(&path, false), "Долина — копия.strata");
        std::fs::write(dir.path().join("Долина — копия.strata"), []).unwrap();
        assert_eq!(suggested_save_name(&path, false), "Долина — копия 2.strata");
    }

    fn change_fog(app: &mut App, color: [u8; 3]) {
        let mut settings = app.sim.map_metadata.fog.clone();
        settings.caves.color = color;
        app.editor.set_fog(&mut app.sim, settings);
    }

    #[test]
    fn restart_restores_previous_version_save_without_rewriting_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        let legacy = dir.path().join("previous-world.strata");
        let mut old = App::new();
        change_fog(&mut old, [71, 82, 93]);
        Snapshot::capture(&old.sim).unwrap().write(&legacy).unwrap();
        let before = std::fs::read(&legacy).unwrap();
        let mut restarted = App::new();
        restarted
            .open_project(Some(root.clone()), Some(&legacy))
            .unwrap();
        assert_eq!(restarted.sim.map_metadata.fog.caves.color, [71, 82, 93]);
        assert_eq!(restarted.map_path.as_ref(), Some(&legacy));
        assert_eq!(std::fs::read(&legacy).unwrap(), before);
        assert!(!root.join(".strata-workspace.json").exists());
    }

    #[test]
    fn invalid_startup_map_does_not_replace_the_current_document() {
        let dir = tempfile::tempdir().unwrap();
        let map = dir.path().join("broken.strata");
        std::fs::write(&map, b"incomplete saved world").unwrap();
        strata_native::project::remember_map(dir.path(), &map).unwrap();
        let mut app = App::new();
        change_fog(&mut app, [12, 34, 56]);
        assert!(
            app.open_project(Some(dir.path().to_path_buf()), None)
                .is_err()
        );
        assert_eq!(app.sim.map_metadata.fog.caves.color, [12, 34, 56]);
        assert!(app.project_root.is_none() && app.map_path.is_none());
        assert_eq!(std::fs::read(map).unwrap(), b"incomplete saved world");
    }

    #[test]
    fn close_waits_for_an_in_flight_save() {
        let mut app = App::new();
        assert_eq!(app.map_name(), "Новый мир");
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            path: app.save_destination(),
            revision: app.editor.map_revision(),
            result,
        };
        app.request_map_action(MapAction::Close);
        app.poll_storage();
        assert_eq!(
            app.map_request,
            Some(MapRequest::AfterStorage(MapAction::Close))
        );
        tx.send(Ok(())).unwrap();
        app.poll_storage();
        assert_eq!(app.map_request, Some(MapRequest::Exit));
        assert!(!app.editor.has_unsaved_changes());
    }

    #[test]
    fn close_confirms_edits_made_after_the_save_snapshot() {
        let mut app = App::new();
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            path: app.save_destination(),
            revision: app.editor.map_revision(),
            result,
        };
        change_fog(&mut app, [4, 5, 6]);
        app.request_map_action(MapAction::Close);
        tx.send(Ok(())).unwrap();
        app.poll_storage();
        assert_eq!(app.map_request, Some(MapRequest::Confirm(MapAction::Close)));
        assert_eq!(app.sim.map_metadata.fog.caves.color, [4, 5, 6]);
        assert!(app.editor.has_unsaved_changes());
    }

    #[test]
    fn interrupted_save_keeps_the_window_and_draft_open() {
        let mut app = App::new();
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            path: app.save_destination(),
            revision: app.editor.map_revision(),
            result,
        };
        app.request_map_action(MapAction::Close);
        drop(tx);
        app.poll_storage();
        assert!(app.map_request.is_none());
        assert!(app.status.contains("Ошибка сохранения"));
        assert!(app.editor.has_unsaved_changes());
    }
}
