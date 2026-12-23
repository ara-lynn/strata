use rapier2d::prelude::*;
use strata_native::{
    fracture::{Raster, Voxel},
    granular,
    particle_contacts::{ParticleIndex, SolidQuery},
    physics::{BodyKind, PX, Physics},
    world::World,
};
fn bodies() -> Physics {
    let mut p = Physics::new(0.0, 0.0);
    for i in 0..180 {
        let kind = match i % 3 {
            0 => BodyKind::Rock,
            1 => BodyKind::Crate,
            _ => BodyKind::Beam,
        };
        let id = p
            .spawn(
                kind,
                (i % 18 * 26) as f32 - 24.0,
                (i / 18 * 31) as f32 - 16.0,
            )
            .unwrap();
        let prop = p.props.iter().find(|p| p.id == id).unwrap();
        let h = prop.handle;
        let b = &mut p.scene.bodies[h];
        b.set_rotation(Rotation::new(i as f32 * 0.37), false);
        b.set_linvel(Vector::new(i as f32 * 0.01, 0.3), false);
        b.set_angvel(i as f32 * 0.003, false);
        if i % 11 == 0 {
            p.configure_behavior(id, false, true);
        }
        if i % 13 == 0 {
            p.scene.bodies[h].set_enabled(false);
        }
        if i % 17 == 0 {
            p.props.iter_mut().find(|p| p.id == id).unwrap().passable = true;
        }
    }
    let r = Raster::from_full_voxels(
        &(0..80)
            .map(|i| Voxel {
                x: 125 + i % 16,
                y: 110 + i / 16,
                mat: if i % 3 == 0 { 14 } else { 2 },
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let id = p.spawn_raster(r).unwrap();
    p.configure_construction(id, [8.0, 2.0, 1.0, 0.0]);
    p
}
#[test]
fn spatial_queries_match_reference_including_rotations_masks_and_contact_order() {
    let mut p = bodies();
    let mut index = ParticleIndex::default();
    for phase in 0..3 {
        if phase == 1 {
            p.delete_prop(p.props[3].id);
            let b = &mut p.scene.bodies[p.props[10].handle];
            b.set_translation(Vector::new(-15.0 / PX, 25.0 / PX), false);
        }
        if phase == 2 {
            p.spawn(BodyKind::Crate, 12.0, 20.0).unwrap();
        }
        index.rebuild(&p);
        let contacts = index.contacts(&p);
        for y in -40..340 {
            for x in -55..500 {
                let x = x as f32 + 0.37;
                let y = y as f32 + 0.61;
                assert_eq!(
                    contacts.point_solid(x, y),
                    p.point_solid(x, y),
                    "solid {x},{y} phase {phase}"
                );
                assert_eq!(
                    contacts.contact_velocity(x, y),
                    p.contact_velocity(x, y),
                    "velocity {x},{y} phase {phase}"
                );
            }
        }
    }
}
fn world() -> World {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 210, 2);
    }
    w
}
#[test]
fn deposition_and_downhill_keep_identical_material_distribution() {
    let p = bodies();
    let mut index = ParticleIndex::default();
    index.rebuild(&p);
    let contacts = index.contacts(&p);
    let mut a = world();
    let mut b = world();
    for i in 0..1200 {
        let x = (i * 37 % 430 + 30) as f32 + 0.5;
        let y = 207.0 - (i % 9) as f32 * 0.4;
        let mat = [3, 4, 5, 7, 11][i % 5];
        assert_eq!(
            granular::deposit(&mut a, &p, [x, y], mat, i as u64),
            granular::deposit(&mut b, &contacts, [x, y], mat, i as u64)
        );
        assert_eq!(
            granular::downhill(&a, &p, x as i32, y as i32, mat, i % 2 == 0, 1),
            granular::downhill(&b, &contacts, x as i32, y as i32, mat, i % 2 == 0, 1)
        );
    }
    for (key, c) in &a.chunks {
        assert_eq!(c.cells, b.chunks[key].cells);
    }
}
#[test]
fn bulk_rows_match_cell_reads_across_seams_missing_chunks_and_world_edges() {
    let mut w = world();
    w.chunks.remove(&(1, 1));
    for y in [-1, 0, 127, 128, 209, 210, 256, 5119, 5120] {
        for x in [-137, -1, 0, 110, 126, 250, 16300, 16384] {
            for missing in [0, 2] {
                let mut row = [0; 416];
                w.material_row(x, y, &mut row, missing);
                for (i, &m) in row.iter().enumerate() {
                    assert_eq!(m, w.get(x + i as i32, y).unwrap_or(missing));
                }
            }
        }
    }
}
#[test]
fn particle_query_throughput() {
    let p = bodies();
    let mut index = ParticleIndex::default();
    let points: Vec<_> = (0..20000)
        .map(|i| {
            [
                ((i * 137) % 550) as f32 - 40.0,
                ((i * 73) % 390) as f32 - 40.0,
            ]
        })
        .collect();
    let start = std::time::Instant::now();
    let mut reference = 0;
    for q in &points {
        reference += usize::from(p.point_solid(q[0], q[1]));
        std::hint::black_box(p.contact_velocity(q[0], q[1]));
    }
    let old = start.elapsed();
    let start = std::time::Instant::now();
    index.rebuild(&p);
    let contacts = index.contacts(&p);
    let mut indexed = 0;
    for q in &points {
        indexed += usize::from(contacts.point_solid(q[0], q[1]));
        std::hint::black_box(contacts.contact_velocity(q[0], q[1]));
    }
    assert_eq!(reference, indexed);
    eprintln!(
        "180 bodies, 20000 particle solid+velocity queries: reference {old:?}, indexed including rebuild {:?}",
        start.elapsed()
    );
}
