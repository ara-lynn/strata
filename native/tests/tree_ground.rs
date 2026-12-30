use strata_native::{
    fracture::Raster,
    physics::{PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
#[test]
fn a_long_fallen_tree_keeps_ground_contacts_beyond_the_camera_apron() {
    let mut w = World::new(137);
    for y in 0..4 {
        for x in 0..8 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            w.chunks.insert((x, y), c);
        }
    }
    for y in 250..290 {
        for x in 600..950 {
            w.set(x, y, 2);
        }
    }
    let mut p = Physics::new(20.0, 20.0);
    let r = Raster {
        width: 512,
        height: 8,
        origin: [394, 180],
        cells: vec![8; 4096],
        colors: Vec::new(),
        trunk: vec![1; 4096],
    };
    let id = p.make_tree(r, [394.0, 188.0], true).unwrap();
    p.uproot(id);
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].lock_rotations(true, true);
    p.scene.bodies[h].set_angvel(0.0, true);
    let mut player = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    for tick in 0..180 {
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    let body = &p.scene.bodies[h];
    let bottom = body.translation().y * PX + 4.0;
    assert!(
        bottom > 248.0 && bottom < 251.0,
        "tree fell through real terrain outside x=544: bottom={bottom}"
    );
    assert!(body.linvel().length() * PX < 1.0);
}

#[test]
fn burnt_fragment_keeps_ground_after_collider_rebuild() {
    let mut w = World::new(137);
    for y in 0..4 {
        for x in 0..8 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((x, y), c);
        }
    }
    for y in 250..290 {
        for x in 600..950 {
            w.set(x, y, 2);
        }
    }
    let mut p = Physics::new(20.0, 20.0);
    let r = Raster {
        width: 512,
        height: 8,
        origin: [394, 180],
        cells: vec![8; 4096],
        colors: Vec::new(),
        trunk: vec![1; 4096],
    };
    let id = p.make_tree(r, [394.0, 188.0], true).unwrap();
    p.uproot(id);
    // Burning leaves the largest component in its original, sparse canvas.
    // Rebuilt hard colliders must retain real terrain contacts.
    let cuts: Vec<_> = (0..8).flat_map(|y| (0..160).map(move |x| (x, y))).collect();
    assert_eq!(p.burn_wood(id, &cuts), 1280);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    p.scene.bodies[h].lock_rotations(true, true);
    p.scene.bodies[h].set_angvel(0.0, true);
    let mut player = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    for tick in 0..180 {
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    let bottom = p.scene.bodies[h].translation().y * PX + 4.0;
    assert!(
        (248.0..251.0).contains(&bottom),
        "burnt trunk lost real loaded ground: bottom={bottom}"
    );
}
