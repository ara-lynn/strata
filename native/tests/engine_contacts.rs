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
