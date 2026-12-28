//! Separate test executable owns its synthetic catalog; no shared global override.
use rapier2d::prelude::*;
use strata_native::{
    catalog::{self, MATERIALS_JSON, MaterialFile, OBJECTS_JSON},
    engine::{
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::Flows,
    },
    fracture::{Raster, Voxel},
    skeleton::Skeleton,
};
#[test]
fn magnetic_leaf_profile_reaches_joint_loads_and_last_leaf_removal_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut data: MaterialFile = serde_json::from_str(MATERIALS_JSON).unwrap();
    data.materials
        .iter_mut()
        .find(|m| m.id == 14)
        .unwrap()
        .field_response
        .magnetic = 4.0;
    std::fs::write(
        dir.path().join("materials.json"),
        serde_json::to_vec(&data).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.path().join("objects.json"), OBJECTS_JSON).unwrap();
    catalog::initialize(Some(dir.path())).unwrap();
    let mut voxels = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            voxels.push(Voxel { x, y, mat: 14 });
        }
    }
    let mut raster = Raster::from_full_voxels(&voxels).unwrap();
    let mut rig = Skeleton::from_raster(&raster, None).unwrap();
    let pose = Pose::translation(
        (raster.origin[0] as f32 + raster.width as f32 * 0.5) / 16.0,
        (raster.origin[1] as f32 + raster.height as f32 * 0.5) / 16.0,
    );
    let mut fields = Fields::default();
    fields
        .replace(vec![RadialSource {
            id: 1,
            position: [300.0, 200.0],
            radius: 400.0,
            core_radius: 8.0,
            strength: 1200.0,
            channel: Channel::Magnetic,
            owner: None,
        }])
        .unwrap();
    let flows = Flows::default();
    for tick in 0..1800 {
        rig.prepare_forces(
            ForceSources {
                fields: &fields,
                flows: &flows,
            },
            pose,
            7,
            tick,
        );
        rig.step([0.0; 2], [0.0; 2], &[], 0.0);
    }
    assert!(rig.field_active() && rig.field_queries() > 0);
    assert!(rig.bones.iter().any(|b| b.angle.abs() > 0.00001));
    for i in 0..raster.cells.len() {
        if raster.cells[i] == 14 {
            rig.material_changed(raster.width, i, 14, 0);
            raster.cells[i] = 0;
        }
    }
    let mut rebound = rig.clone();
    rebound.bind(&raster);
    let count = rig.field_queries();
    for tick in 1800..1860 {
        for s in [&mut rig, &mut rebound] {
            s.prepare_forces(
                ForceSources {
                    fields: &fields,
                    flows: &flows,
                },
                pose,
                7,
                tick,
            );
            s.step([0.0; 2], [0.0; 2], &[], 0.0);
            assert!(!s.external_active());
        }
        for (a, b) in rig.bones.iter().zip(&rebound.bones) {
            assert!((a.angle - b.angle).abs() < 0.00001);
        }
    }
    assert_eq!(
        rig.field_queries(),
        count,
        "nonmagnetic wood kept querying the field"
    );
}
