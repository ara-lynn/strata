use rapier2d::prelude::*;
use strata_native::engine::{cell_contacts::CellContacts, terrain_mesh};

#[test]
fn exact_cell_contact_detects_a_corner_between_point_probes() {
    let scale = 16.0;
    let mut scene = PhysicsWorld::new();
    let h = scene.insert_collider(
        ColliderBuilder::ball(0.05 / scale).translation(Vector::new(0.2 / scale, 0.2 / scale)),
        None,
    );
    for x in [0.01, 0.5, 0.99] {
        for y in [0.01, 0.5, 0.99] {
            assert!(!scene.colliders[h].shape().contains_point(
                scene.colliders[h].position(),
                Vector::new(x / scale, y / scale)
            ));
        }
    }
    let mut contacts = CellContacts::default();
    contacts.rebuild(&scene, std::iter::once(h), scale);
    assert!(contacts.overlaps(&scene, 0, 0));
    assert!(!contacts.overlaps(&scene, -1, 0));
    scene.colliders[h].set_translation(Vector::new(1.2 / scale, 0.2 / scale));
    contacts.rebuild(&scene, std::iter::once(h), scale);
    assert!(!contacts.overlaps(&scene, 0, 0));
    assert!(contacts.overlaps(&scene, 1, 0));
}

#[test]
fn independent_collision_classes_keep_the_foundation_geometry_stable() {
    let mut cells = [0; 1024];
    cells[16 * 32..].fill(1);
    let before = terrain_mesh::rectangles(&cells);
    cells[15 * 32 + 31] = 2;
    let after = terrain_mesh::rectangles(&cells);
    assert_eq!(before, vec![[0, 16, 32, 16]]);
    assert!(after.contains(&before[0]));
    assert_eq!(after.iter().map(|r| r[2] * r[3]).sum::<i32>(), 513);
}

#[test]
fn empty_contact_region_never_rejects_an_actual_cell_overlap() {
    let mut scene = PhysicsWorld::new();
    let mut handles = Vec::new();
    for (x, y) in [
        (-32.01, -0.01),
        (-0.01, 31.99),
        (32.01, 32.01),
        (63.99, -32.01),
    ] {
        handles.push(scene.insert_collider(
            ColliderBuilder::ball(0.12).translation(Vector::new(x, y)),
            None,
        ));
    }
    let sensor = scene.insert_collider(
        ColliderBuilder::ball(2.0)
            .translation(Vector::new(150.0, 150.0))
            .sensor(true),
        None,
    );
    let mut contacts = CellContacts::default();
    contacts.rebuild(
        &scene,
        handles.into_iter().chain(std::iter::once(sensor)),
        1.0,
    );
    assert!(!contacts.may_overlap_cells([145, 145], [155, 155]));
    let mut hits = 0;
    for y in -35..66 {
        for x in -35..66 {
            if contacts.overlaps(&scene, x, y) {
                hits += 1;
                assert!(contacts.may_overlap_cells([x, y], [x, y]));
                assert!(contacts.may_overlap_cells([x - 4, y - 6], [x + 4, y + 3]));
            }
        }
    }
    assert!(hits >= 4);
    contacts.rebuild(&scene, std::iter::empty(), 1.0);
    assert!(!contacts.may_overlap_cells([-40, -40], [70, 70]));
}
