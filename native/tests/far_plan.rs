use strata_native::{
    editor::{Asset, ObjectSpec},
    far_plan::{Baker, FarObject, FarPlan},
    save::Snapshot,
    simulation::Simulation,
    terrain::Terrain,
};
#[test]
fn far_plan_is_deterministic_independent_and_persistent() {
    let mut a = FarPlan::default();
    a.ensure(Terrain::new(137));
    let mut b = FarPlan::default();
    b.ensure(Terrain::new(137));
    assert!(a.objects.len() > 100);
    assert!(a.objects.iter().any(|o| o.spec.asset == Asset::Spruce));
    assert!(a.objects.iter().any(|o| o.spec.asset == Asset::Cliff));
    assert_eq!(
        serde_json::to_vec(&a).unwrap(),
        serde_json::to_vec(&b).unwrap()
    );
    let count = a.objects.len();
    a.ensure(Terrain::new(137));
    assert_eq!(count, a.objects.len());
    let mut s = Simulation::new(137);
    let bodies = s.physics.props.len();
    s.map_metadata.far_plan = a;
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.map_metadata.far_plan.objects.len(), count);
    assert_eq!(s.physics.props.len(), bodies);
    assert_eq!(
        restored
            .map_metadata
            .far_plan
            .ground
            .as_ref()
            .unwrap()
            .points,
        s.map_metadata.far_plan.ground.as_ref().unwrap().points
    );
    assert!(
        restored
            .map_metadata
            .far_plan
            .objects
            .iter()
            .all(|o| !o.spec.physics_enabled && !o.spec.destructible)
    );
}
#[test]
fn adjacent_tiles_match_complete_object_raster_without_clipping() {
    let plan = FarPlan {
        ground: Some(Default::default()),
        generated: true,
        revision: 1,
        objects: vec![FarObject {
            position: [128, 170],
            spec: ObjectSpec {
                asset: Asset::Tree,
                width: 85,
                height: 120,
                seed: 42,
                ..Default::default()
            },
        }],
    };
    let r = plan.objects[0].spec.raster([128, 170]).unwrap();
    let mut baker = Baker::default();
    let mut opaque = 0;
    for cy in 0..2 {
        for cx in 0..2 {
            let key = [cx, cy];
            let tile = baker.tile(&plan, key);
            assert_eq!(tile, baker.tile(&plan, key));
            for y in 0..128 {
                for x in 0..128 {
                    let rx = cx * 128 + x - r.origin[0];
                    let ry = cy * 128 + y - r.origin[1];
                    let expected = rx >= 0
                        && ry >= 0
                        && (rx as usize) < r.width
                        && (ry as usize) < r.height
                        && r.cells[ry as usize * r.width + rx as usize] != 0;
                    let pixel = tile[(y * 128 + x) as usize];
                    assert_eq!(pixel != 0, expected);
                    if pixel != 0 {
                        opaque += 1;
                        let c = r.colors[ry as usize * r.width + rx as usize];
                        assert_eq!(pixel & 255, c >> 16 & 255);
                    }
                }
            }
        }
    }
    assert_eq!(opaque, r.cells.iter().filter(|&&m| m != 0).count());
}

#[test]
fn far_ground_supports_every_generated_object_and_upgrades_old_maps() {
    let mut plan = FarPlan::default();
    plan.ensure(Terrain::new(137));
    let ground = plan.ground.as_ref().unwrap();
    for object in &plan.objects {
        assert!(
            ground.height(object.position[0]).unwrap() < object.position[1],
            "unsupported object at {:?}",
            object.position
        );
    }
    let mut json = serde_json::to_value(&plan).unwrap();
    json.as_object_mut().unwrap().remove("ground");
    let mut old: FarPlan = serde_json::from_value(json).unwrap();
    let objects = serde_json::to_vec(&old.objects).unwrap();
    let revision = old.revision;
    old.ensure(Terrain::new(137));
    assert!(old.ground.is_some());
    assert_ne!(old.revision, revision);
    assert_eq!(serde_json::to_vec(&old.objects).unwrap(), objects);
    let revision = old.revision;
    old.ensure(Terrain::new(137));
    assert_eq!(old.revision, revision);
}

#[test]
fn far_ground_has_no_gaps_at_tile_boundaries() {
    use strata_native::far_plan::FarGround;
    let plan = FarPlan {
        generated: true,
        ground: Some(FarGround {
            points: vec![[0, 115], [256, 141]],
        }),
        ..Default::default()
    };
    let mut baker = Baker::default();
    for cy in 0..2 {
        for cx in 0..2 {
            let pixels = baker.tile(&plan, [cx, cy]);
            for y in 0..128 {
                for x in 0..128 {
                    let height = plan.ground.as_ref().unwrap().height(cx * 128 + x).unwrap();
                    let pixel = pixels[(y * 128 + x) as usize];
                    assert_eq!(pixel != 0, cy * 128 + y >= height);
                    if pixel != 0 {
                        assert_eq!(pixel >> 24, 254);
                    }
                }
            }
        }
    }
}
