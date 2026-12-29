use strata_native::{
    catalog,
    engine::material::Phase,
    material_thermal::{CellStatus, CellThermalModel, PinnedThermalCell},
    terrain::{AREA, Chunk},
    world::World,
};
fn setup() -> (World, CellThermalModel) {
    let mut world = World::new(137);
    for x in 0..2 {
        world.chunks.insert(
            (x, 0),
            Chunk {
                may_have_lava: false,
                cells: vec![0; AREA],
                background: vec![0; AREA],
                water: vec![0.0; AREA],
                anchors: vec![0; AREA],
                dirty: false,
                modified: false,
                water_on_gpu: false,
                collision_revision: [0; 16],
            },
        );
    }
    let catalog = catalog::get();
    let library = catalog.material_library();
    let water = library
        .material(catalog.material_index(255).unwrap())
        .unwrap();
    let curve = library
        .substance(water.substance)
        .unwrap()
        .thermal
        .clone()
        .unwrap();
    (world, CellThermalModel::new(curve, 13, 1.0, 1.0).unwrap())
}
#[test]
fn melt_freeze_and_latent_plateau_cross_chunk_boundary() {
    let (mut world, model) = setup();
    for x in [127, 128] {
        world.set(x, 12, 13);
        let mut cell = PinnedThermalCell::bind(&world, [x, 12], &model, 253.15).unwrap();
        let initial = cell.state();
        let before_revision = world.chunks.get(&(x / 128, 0)).unwrap().collision_revision;
        for heat in [42.0, 167.0] {
            assert_eq!(
                cell.exchange(&mut world, heat).unwrap().status,
                CellStatus::Applied
            );
        }
        let sample = cell.sample().unwrap();
        assert_eq!(sample.temperature_k, 273.15);
        assert!((sample.upper_fraction - 0.5).abs() < 1e-12);
        assert_eq!(world.get(x, 12), Some(13)); // mixed phase is retained, not duplicated
        assert_eq!(
            world.chunks.get(&(x / 128, 0)).unwrap().collision_revision,
            before_revision
        );
        cell.exchange(&mut world, 167.0).unwrap();
        assert_eq!(cell.carrier(), Phase::Liquid);
        assert_eq!(world.get(x, 12), Some(0));
        let (key, index) = World::location(x, 12);
        let chunk = world.chunks.get(&key).unwrap();
        assert_eq!(chunk.water[index], 1.0);
        assert_ne!(chunk.collision_revision, before_revision);
        assert!(chunk.modified && chunk.dirty);
        cell.exchange(&mut world, initial.enthalpy() - cell.state().enthalpy())
            .unwrap();
        assert_eq!(cell.state(), initial);
        assert_eq!(cell.carrier(), Phase::Solid);
        assert_eq!(world.get(x, 12), Some(13));
        assert_eq!(world.chunks.get(&key).unwrap().water[index], 0.0);
    }
}
#[test]
fn ownership_capacity_and_missing_chunk_leave_both_sides_unchanged() {
    let (mut world, model) = setup();
    world.set(127, 12, 13);
    let mut cell = PinnedThermalCell::bind(&world, [127, 12], &model, 253.15).unwrap();
    let original = cell.state();
    let (key, index) = World::location(127, 12);
    world.chunks.get_mut(&key).unwrap().water_on_gpu = true;
    let refused = cell.exchange(&mut world, 376.0).unwrap();
    assert_eq!(refused.status, CellStatus::GpuOwned);
    assert_eq!(refused.energy.remaining, 376.0);
    assert_eq!(refused.energy.accepted, 0.0);
    assert_eq!(cell.state(), original);
    world.chunks.get_mut(&key).unwrap().water_on_gpu = false;
    world.chunks.get_mut(&key).unwrap().water[index] = 0.25;
    assert_eq!(
        cell.exchange(&mut world, 376.0).unwrap().status,
        CellStatus::CarrierChanged
    );
    assert_eq!(cell.state(), original);
    assert_eq!(world.get(127, 12), Some(13));
    assert_eq!(world.chunks.get(&key).unwrap().water[index], 0.25);
    world.chunks.remove(&key);
    assert_eq!(
        cell.exchange(&mut world, -20.0).unwrap().status,
        CellStatus::Unavailable
    );
    assert_eq!(cell.state(), original);
}
#[test]
fn displaced_or_changed_carrier_cannot_be_overwritten() {
    let (mut world, model) = setup();
    let (key, index) = World::location(128, 12);
    world.chunks.get_mut(&key).unwrap().water[index] = 1.0;
    let mut cell = PinnedThermalCell::bind(&world, [128, 12], &model, 283.15).unwrap();
    let original = cell.state();
    world.set(128, 12, 2);
    assert_eq!(
        cell.exchange(&mut world, -500.0).unwrap().status,
        CellStatus::CarrierChanged
    );
    assert_eq!(cell.state(), original);
    assert_eq!(world.get(128, 12), Some(2));
    world.set(128, 12, 0);
    world.chunks.get_mut(&key).unwrap().water[index] = 0.5;
    assert_eq!(
        cell.exchange(&mut world, -500.0).unwrap().status,
        CellStatus::CarrierChanged
    );
    assert_eq!(cell.state(), original);
}
#[test]
fn invalid_heat_and_absolute_zero_preserve_energy_budget() {
    let (mut world, model) = setup();
    world.set(127, 12, 13);
    let mut cell = PinnedThermalCell::bind(&world, [127, 12], &model, 253.15).unwrap();
    let initial = cell.state();
    assert!(cell.exchange(&mut world, f64::NAN).is_err());
    assert_eq!(cell.state(), initial);
    let q = cell.exchange(&mut world, -10000.0).unwrap();
    assert_eq!(cell.sample().unwrap().temperature_k, 0.0);
    assert_eq!(q.energy.accepted + q.energy.remaining, -10000.0);
    assert_eq!(cell.state().mass(), initial.mass());
    assert_eq!(world.get(127, 12), Some(13));
}
#[test]
fn fixed_energy_schedule_is_independent_of_render_partition() {
    let (mut world, model) = setup();
    for fps in [30, 60, 144] {
        world.set(127, 12, 13);
        let (key, index) = World::location(127, 12);
        world.chunks.get_mut(&key).unwrap().water[index] = 0.0;
        let mut cell = PinnedThermalCell::bind(&world, [127, 12], &model, 253.15).unwrap();
        let mut remaining = 500.0;
        for step in 0..fps {
            let q = if step + 1 == fps {
                remaining
            } else {
                500.0 / f64::from(fps)
            };
            let applied = cell.exchange(&mut world, q).unwrap();
            remaining -= applied.energy.accepted;
        }
        assert!((cell.state().enthalpy() - 458.0).abs() < 1e-9);
        assert_eq!(cell.carrier(), Phase::Liquid);
        assert_eq!(world.chunks.get(&key).unwrap().water[index], 1.0);
    }
}
