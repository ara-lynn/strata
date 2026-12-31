use std::{
    path::Path,
    time::{Duration, Instant},
};
use strata_native::{
    content_reload::{Event, Watcher},
    game_data::GamePack,
};

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata"),
        dir.path(),
    );
    dir
}
fn edit(root: &Path, file: &str, change: impl FnOnce(&mut serde_json::Value)) {
    let path = root.join(file);
    let mut value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}
fn wait(watcher: &Watcher) -> Event {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(event) = watcher.poll() {
            return event;
        }
        assert!(Instant::now() < deadline, "content worker did not respond");
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn embedded_and_external_packages_preserve_pixels_layout_and_parameters() {
    let dir = fixture();
    // The live editor may legitimately modify the shared project while tests run.
    // Compare the embedded build snapshot with an identical external snapshot.
    std::fs::write(
        dir.path().join("catalog/materials.json"),
        strata_native::catalog::MATERIALS_JSON,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("catalog/objects.json"),
        strata_native::catalog::OBJECTS_JSON,
    )
    .unwrap();
    let embedded = GamePack::load(None, None).unwrap();
    let external = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(embedded.live_compatible(&external));
    assert_eq!(embedded.live.atlas, external.live.atlas);
    assert_eq!(external.actors[0].frame, [20, 28]);
    assert_eq!(external.actors[2].body, [14.0, 32.0]);
    assert_eq!(external.live.weapons[2].projectile_speed, 460.0);
    assert_eq!(external.world.snow_region, [11800, 13400]);
}
#[test]
fn physical_or_geometry_changes_require_restart_but_weapon_and_pixels_are_live() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "weapons.json", |v| {
        v["weapons"][0]["cooldown"] = 0.4.into()
    });
    let path = dir.path().join("assets/fox.rgba");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[0] ^= 64;
    std::fs::write(path, bytes).unwrap();
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(base.live_compatible(&changed));
    assert_ne!(base.live.atlas, changed.live.atlas);
    assert_eq!(base.live.weapons[0].cooldown, 0.65);
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][2]["density"] = 95.into()
    });
    assert!(!base.live_compatible(&GamePack::load(Some(dir.path()), None).unwrap()));
}
#[test]
fn worker_reloads_without_render_loop_io_rejects_bad_data_and_recovers() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "weapons.json", |v| {
        v["weapons"][0]["cooldown"] = 0.31.into()
    });
    match wait(&watcher) {
        Event::Ready(data) => assert_eq!(data.weapons[0].cooldown, 0.31),
        _ => panic!("valid edit must become live"),
    }
    std::fs::write(dir.path().join("weapons.json"), b"{incomplete").unwrap();
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
    assert_eq!(base.live.weapons[0].cooldown, 0.65);
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata/weapons.json"),
        dir.path().join("weapons.json"),
    )
    .unwrap();
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Ready(_)));
    edit(dir.path(), "actors.json", |v| {
        v["actors"][1]["body"][0] = 12.into()
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
}
#[test]
fn invalid_paths_atlas_lengths_and_duplicate_weapons_are_rejected() {
    let dir = fixture();
    edit(dir.path(), "game.json", |v| {
        v["actors"] = "../actors.json".into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    let dir = fixture();
    edit(dir.path(), "actors.json", |v| {
        v["actors"][3]["body"] = serde_json::json!([4, 50])
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    let dir = fixture();
    std::fs::write(dir.path().join("assets/fox.rgba"), [0; 4]).unwrap();
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    let dir = fixture();
    edit(dir.path(), "weapons.json", |v| {
        v["weapons"][0]["id"] = "Grenade".into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}
#[cfg(unix)]
#[test]
fn resource_symlinks_cannot_escape_the_selected_game() {
    let dir = fixture();
    let outside = tempfile::NamedTempFile::new().unwrap();
    let path = dir.path().join("assets/fox.rgba");
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(outside.path(), path).unwrap();
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}
#[test]
fn game_check_selects_an_external_package_without_changing_the_executable() {
    let dir = fixture();
    edit(dir.path(), "game.json", |v| {
        v["id"] = "example_game".into();
        v["name"] = "Example game".into();
    });
    edit(dir.path(), "weapons.json", |v| {
        v["weapons"][0]["name"] = "Example weapon".into()
    });
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_strata-native"))
        .arg("--game-check")
        .arg("--game-dir")
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("GAME PASS: example_game"));
}
#[test]
fn save_identity_keeps_legacy_maps_compatible_and_rejects_another_game() {
    let sim = strata_native::simulation::Simulation::new(137);
    let snapshot = strata_native::save::Snapshot::capture(&sim).unwrap();
    let mut value = serde_json::to_value(snapshot).unwrap();
    value.as_object_mut().unwrap().remove("game_id");
    value.as_object_mut().unwrap().remove("surface_profile");
    serde_json::from_value::<strata_native::save::Snapshot>(value.clone())
        .unwrap()
        .restore()
        .unwrap();
    value["game_id"] = "another_game".into();
    assert!(
        serde_json::from_value::<strata_native::save::Snapshot>(value.clone())
            .unwrap()
            .restore()
            .is_err()
    );
    value["game_id"] = "strata".into();
    let mut profile = strata_native::game_data::default_surface();
    profile.base_height += 1.0;
    value["surface_profile"] = serde_json::to_value(profile).unwrap();
    assert!(
        serde_json::from_value::<strata_native::save::Snapshot>(value)
            .unwrap()
            .restore()
            .is_err()
    );
}

fn appearance_output(root: &Path) -> String {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_strata-native"))
        .arg("--appearance-check")
        .arg("--game-dir")
        .arg(root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn appearance_is_optional_for_old_packets_and_changes_real_generated_art() {
    let dir = fixture();
    let standard = appearance_output(dir.path());
    edit(dir.path(), "game.json", |v| {
        v.as_object_mut().unwrap().remove("appearance");
    });
    assert_eq!(standard, appearance_output(dir.path()));
    edit(dir.path(), "game.json", |v| {
        v["appearance"] = "appearance.json".into()
    });
    edit(dir.path(), "appearance.json", |v| {
        v["foliage"]["green"] = serde_json::to_value(vec!["#b54762"; 8]).unwrap()
    });
    let changed = appearance_output(dir.path());
    assert_ne!(standard.split(';').next(), changed.split(';').next());
    assert_eq!(standard.split(';').nth(1), changed.split(';').nth(1));
    edit(dir.path(), "appearance.json", |v| {
        v["grass"]["dry"] = serde_json::to_value(vec!["#b54762"; 4]).unwrap();
        v["fog"]["forest"]["color"] = serde_json::json!([30, 60, 90]);
    });
    let changed = appearance_output(dir.path());
    assert_ne!(standard.split(';').nth(1), changed.split(';').nth(1));
    assert!(changed.contains("[30,60,90]"));
}
#[test]
fn appearance_updates_are_validated_and_require_a_restart() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "appearance.json", |v| {
        v["grass"]["flower_center"] = "#c4aa60".into()
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    edit(dir.path(), "appearance.json", |v| {
        v["foliage"]["needles"][0] = "bad color".into()
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn field_sources_are_validated_before_start_and_require_restart() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "world.json", |v| {
        v["field_sources"] = serde_json::json!([{
            "id":1,"position":[200.0,120.0],"radius":90.0,"core_radius":5.0,"strength":1200.0,"channel":"magnetic"
        }])
    });
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    assert_eq!(
        GamePack::load(Some(dir.path()), None)
            .unwrap()
            .world
            .field_sources
            .len(),
        1
    );
    edit(dir.path(), "world.json", |v| {
        v["field_sources"][0]["radius"] = (-1).into()
    });
    assert!(matches!(wait(&watcher), Event::Failed(_)));
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn actor_physics_defaults_and_validation_keep_old_packets_compatible() {
    let dir = fixture();
    let current = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(current.actors[0].physics().mass, 70.0);
    assert_eq!(current.actors[0].physics().gravity_scale, 650.0 / 1200.0);
    assert_eq!(current.actors[0].physics().flow_resistance, 35.0);
    assert_eq!(current.actors[0].physics().water_resistance, 280.0);
    edit(dir.path(), "actors.json", |v| {
        for a in v["actors"].as_array_mut().unwrap() {
            a["physics"]
                .as_object_mut()
                .unwrap()
                .remove("flow_resistance");
            a["physics"]
                .as_object_mut()
                .unwrap()
                .remove("water_resistance");
        }
    });
    let prior = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(
        prior
            .actors
            .iter()
            .all(|a| a.physics().flow_resistance == 0.0 && a.physics().water_resistance == 0.0)
    );
    edit(dir.path(), "actors.json", |v| {
        for a in v["actors"].as_array_mut().unwrap() {
            a.as_object_mut().unwrap().remove("physics");
        }
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    for (a, b) in old.actors.iter().zip(&current.actors) {
        let mut expected = *b.physics();
        expected.flow_resistance = 0.0;
        expected.water_resistance = 0.0;
        assert_eq!(a.physics(), &expected);
    }
    edit(
        dir.path(),
        "actors.json",
        |v| v["actors"][0]["physics"] = serde_json::json!({"mass":0,"gravity_scale":0.5,"field_response":{"magnetic":0},"field_decay":8}),
    );
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    edit(dir.path(), "actors.json", |v| {
        v["actors"][0]["physics"]["mass"] = 123.into();
        v["actors"][0]["physics"]["field_response"]["magnetic"] = (-1).into();
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    edit(dir.path(), "actors.json", |v| {
        v["actors"][0]["physics"]["field_response"]["magnetic"] = 0.5.into();
        v["actors"][0]["physics"]["field_decay"] = (-1).into();
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    for bad in [-1.0, 10001.0] {
        edit(dir.path(), "actors.json", |v| {
            v["actors"][0]["physics"]["field_decay"] = 8.into();
            v["actors"][0]["physics"]["flow_resistance"] = bad.into();
        });
        assert!(GamePack::load(Some(dir.path()), None).is_err());
    }
    for bad in [-1.0, 10001.0] {
        edit(dir.path(), "actors.json", |v| {
            v["actors"][0]["physics"]["flow_resistance"] = 35.into();
            v["actors"][0]["physics"]["water_resistance"] = bad.into();
        });
        assert!(GamePack::load(Some(dir.path()), None).is_err());
    }
}
#[test]
fn gpu_gas_response_is_frozen_validated_and_old_worlds_default_to_zero() {
    let dir = fixture();
    let current = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(current.world.gas_flow.smoke.linear_drag, 12.0);
    edit(dir.path(), "world.json", |v| {
        v.as_object_mut().unwrap().remove("gas_flow");
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(old.world.gas_flow.smoke.linear_drag, 0.0);
    assert_eq!(old.world.gas_flow.flame.linear_drag, 0.0);
    edit(
        dir.path(),
        "world.json",
        |v| {
            v["gas_flow"] =
                serde_json::json!({"smoke":{"linear_drag":61},"flame":{"linear_drag":8}})
        },
    );
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn insect_force_profiles_are_frozen_and_invalid_response_is_rejected() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "catalog/objects.json", |v| {
        v["insects"]["fly"]["flow_response"]["linear_drag"] = 5.into()
    });
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&changed));
    edit(dir.path(), "catalog/objects.json", |v| {
        v["insects"]["fly"]["flow_response"]["linear_drag"] = 100.into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn gas_field_responses_are_validated_frozen_and_optional_for_old_packs() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "world.json", |v| {
        v.as_object_mut().unwrap().remove("gas_fields");
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(old.world.gas_fields.smoke.magnetic, 0.0);
    edit(dir.path(), "world.json", |v| {
        v["gas_fields"] = serde_json::json!({"flame":{"magnetic":2}})
    });
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(changed.world.gas_fields.flame.magnetic, 2.0);
    assert!(!base.live_compatible(&changed));
    edit(dir.path(), "world.json", |v| {
        v["gas_fields"]["flame"]["magnetic"] = 17.into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn lake_recipe_is_optional_validated_and_requires_restart() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "world.json", |v| {
        v.as_object_mut().unwrap().remove("lakes");
        v["generator"] = "strata_v4".into();
    });
    let legacy = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!legacy.world.lakes.enabled);
    assert!(!base.live_compatible(&legacy));
    edit(dir.path(), "world.json", |v| {
        v["lakes"] = serde_json::to_value(base.world.lakes).unwrap()
    });
    edit(dir.path(), "world.json", |v| {
        v["lakes"]["surface_spacing"] = 0.into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn algae_dimensions_live_in_the_game_palette_and_are_validated() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(base.appearance.grass.algae_height, [18, 32]);
    edit(dir.path(), "appearance.json", |v| {
        v["grass"]["algae_height"] = serde_json::json!([20, 36])
    });
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&changed));
    edit(dir.path(), "appearance.json", |v| {
        v["grass"]["algae_stride"] = 0.into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
}

#[test]
fn weather_recipes_are_package_data_and_require_restart() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "world.json", |v| {
        v["weather"]["rain"]["attempts_per_tick"] = 1.into();
        v["weather"]["drips"]["ceiling_materials"] = serde_json::json!([2]);
    });
    let next = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&next));
    assert_eq!(next.weather.profile.rain.attempts_per_tick, 1);
    assert!(next.weather.supports_drip(2));
    assert!(!next.weather.supports_drip(1));
    edit(dir.path(), "world.json", |v| {
        v["weather"]["drips"]["period_ticks"] = 0.into();
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    edit(dir.path(), "world.json", |v| {
        v.as_object_mut().unwrap().remove("weather");
    });
    let legacy = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(
        legacy.world.weather,
        strata_native::weather_data::WeatherProfile::default()
    );
    assert!(!base.live_compatible(&legacy));
}

#[test]
fn old_weather_profile_without_snowfall_keeps_its_defaults() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "world.json", |v| {
        v["weather"].as_object_mut().unwrap().remove("snow");
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(old.world.weather, base.world.weather);
    assert!(base.live_compatible(&old));
    edit(dir.path(), "world.json", |v| {
        v["weather"]["snow"] = serde_json::json!({"enabled":true});
    });
    assert!(
        GamePack::load(Some(dir.path()), None).is_err(),
        "partial new recipe must not silently blend values"
    );
}

#[test]
fn effect_presets_reload_live_reject_invalid_ranges_and_keep_legacy_packages() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(base.live.effects, strata_native::effect_data::legacy());
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "effects.json", |v| {
        v["muzzle"]["flash"]["color"] = serde_json::json!([0.2, 0.5, 1.0]);
    });
    watcher.request();
    let next = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(base.live_compatible(&next));
    match wait(&watcher) {
        Event::Ready(data) => {
            assert_eq!(data.effects.data().muzzle.flash.color, [0.2, 0.5, 1.0]);
            assert_eq!(data.atlas, base.live.atlas);
            assert_eq!(data.weapons, base.live.weapons);
        }
        _ => panic!("effect update must be live"),
    }
    edit(dir.path(), "effects.json", |v| {
        v["impact"]["wave"]["radius_range"] = serde_json::json!([80, 20]);
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata/effects.json"),
        dir.path().join("effects.json"),
    )
    .unwrap();
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Ready(_)));
    edit(dir.path(), "game.json", |v| {
        v.as_object_mut().unwrap().remove("effects");
    });
    std::fs::remove_file(dir.path().join("effects.json")).unwrap();
    let legacy = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(legacy.live.effects, strata_native::effect_data::legacy());
}

#[test]
fn particle_damping_edits_require_restart_and_invalid_profiles_are_rejected() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][3]["particle_motion"]["air_drag"] = 8.0.into();
    });
    let edited = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&edited));
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][3]["particle_motion"] = serde_json::json!({"air_drag":8});
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn blast_impulse_curve_is_live_validated_and_optional_for_old_packs() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(
        dir.path(),
        "weapons.json",
        |v| v["blast_impulse"] = serde_json::json!({"reference_radius":16,"scale_range":[1,3]}),
    );
    let edited = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(base.live_compatible(&edited));
    watcher.request();
    match wait(&watcher) {
        Event::Ready(data) => assert_eq!(data.blast_impulse.scale(32.0), 2.0),
        _ => panic!("blast curve must hot reload"),
    }
    assert_eq!(
        base.live.blast_impulse.scale(32.0).to_bits(),
        (32.0_f32 / 22.0).to_bits()
    );
    for invalid in [
        serde_json::json!({"reference_radius":16}),
        serde_json::json!({"reference_radius":0,"scale_range":[1,2]}),
        serde_json::json!({"reference_radius":22,"scale_range":[2,1]}),
        serde_json::json!({"reference_radius":22,"scale_range":[1,2],"typo":0}),
    ] {
        edit(dir.path(), "weapons.json", |v| v["blast_impulse"] = invalid);
        assert!(GamePack::load(Some(dir.path()), None).is_err());
    }
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
    edit(dir.path(), "weapons.json", |v| {
        v.as_object_mut().unwrap().remove("blast_impulse");
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(old.live.blast_impulse, base.live.blast_impulse);
    watcher.request();
    match wait(&watcher) {
        Event::Ready(data) => assert_eq!(data.blast_impulse, base.live.blast_impulse),
        _ => panic!("legacy curve did not recover"),
    }
}

#[test]
fn particle_blast_response_is_physical_frozen_and_rejects_invalid_edits() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][4]["particle_blast_response"] = 1.25.into()
    });
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&changed));
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][4]["particle_blast_response"] = (-1).into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn particle_flutter_profiles_are_frozen_and_reject_incomplete_definitions() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][14]["particle_flutter"]["profile"]["lateral_air_speed"]["base"] = 12.into()
    });
    let next = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&next));
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    edit(dir.path(), "catalog/materials.json", |v| {
        v["materials"][14]["particle_flutter"] = serde_json::json!({"model":"harmonic"})
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn leaf_water_recipe_is_frozen_validated_and_not_partially_hot_applied() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "catalog/objects.json", |v| {
        v["leaf_water"]["hold_time_base"] = 3.into()
    });
    assert!(!base.live_compatible(&GamePack::load(Some(dir.path()), None).unwrap()));
    watcher.request();
    assert!(matches!(wait(&watcher), Event::RestartRequired));
    edit(dir.path(), "catalog/objects.json", |v| {
        v["leaf_water"] = serde_json::json!({"hold_time_base":3})
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn gravity_gun_is_live_validated_and_optional_in_old_eight_weapon_packs() {
    use strata_native::weapons::Weapon;
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "weapons.json", |v| {
        v["gravity_gun"]["throw_speed"] = 420.into();
    });
    watcher.request();
    match wait(&watcher) {
        Event::Ready(data) => assert_eq!(data.gravity_gun.throw_speed, 420.0),
        _ => panic!("live gun recipe"),
    }
    assert!(base.live_compatible(&GamePack::load(Some(dir.path()), None).unwrap()));
    edit(dir.path(), "weapons.json", |v| {
        v["gravity_gun"]["range"] = (-1).into();
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
    edit(dir.path(), "weapons.json", |v| {
        v.as_object_mut().unwrap().remove("gravity_gun");
        v["weapons"]
            .as_array_mut()
            .unwrap()
            .retain(|w| w["id"] != "GravityGun");
    });
    let legacy = GamePack::load(Some(dir.path()), None).unwrap();
    assert_eq!(legacy.live.weapons.len(), Weapon::ALL.len());
    assert_eq!(legacy.live.weapons[8].id, Weapon::GravityGun);
    assert_eq!(legacy.live.gravity_gun, Default::default());
}
#[test]
fn motion_air_recipe_hot_reloads_without_changing_physics_or_atlases() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "effects.json", |v| {
        v["motion_air"]["strength"] = 4.into()
    });
    watcher.request();
    match wait(&watcher) {
        Event::Ready(data) => {
            assert_eq!(data.effects.data().motion_air.strength, 4.0);
            assert_eq!(data.atlas, base.live.atlas);
        }
        _ => panic!("motion air must update live"),
    }
    assert!(base.live_compatible(&GamePack::load(Some(dir.path()), None).unwrap()));
    edit(dir.path(), "effects.json", |v| {
        v["motion_air"]["wake_seconds"] = 2.into()
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn physical_motion_wind_hot_reloads_as_validated_effect_recipe() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    let watcher = Watcher::for_pack(&base);
    edit(dir.path(), "effects.json", |v| {
        v["motion_wind"]["max_velocity"] = 180.into()
    });
    watcher.request();
    match wait(&watcher) {
        Event::Ready(data) => {
            assert_eq!(data.effects.data().motion_wind.max_velocity, 180.0);
            assert_eq!(data.atlas, base.live.atlas);
        }
        _ => panic!("physical air recipe must update live"),
    }
    assert!(base.live_compatible(&GamePack::load(Some(dir.path()), None).unwrap()));
    edit(dir.path(), "effects.json", |v| {
        v["motion_wind"]["velocity_scale"] = 10.into()
    });
    watcher.request();
    assert!(matches!(wait(&watcher), Event::Failed(_)));
}

#[test]
fn landscape_is_validated_frozen_and_optional_for_old_packages() {
    let dir = fixture();
    let base = GamePack::load(Some(dir.path()), None).unwrap();
    edit(dir.path(), "world.json", |v| {
        v["landscape"]["mountain_height"] = 625.into()
    });
    let changed = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!base.live_compatible(&changed));
    edit(dir.path(), "world.json", |v| {
        v["landscape"]["depressions"][0][1] = 0.into()
    });
    assert!(GamePack::load(Some(dir.path()), None).is_err());
    edit(dir.path(), "world.json", |v| {
        v.as_object_mut().unwrap().remove("landscape");
    });
    let old = GamePack::load(Some(dir.path()), None).unwrap();
    assert!(!old.world.landscape.enabled);
    assert!(!base.live_compatible(&old));
}
