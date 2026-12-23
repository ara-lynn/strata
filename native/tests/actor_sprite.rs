use strata_native::{
    actor::{Animation, FRAMES, HEIGHT, WIDTH, atlas},
    simulation::Player,
};
#[test]
fn guide_frames_keep_transparency_feet_alignment_and_exact_mirrored_pixels() {
    let pixels = atlas();
    assert_eq!(pixels.len(), WIDTH * HEIGHT);
    let backdrop = [0x79e6ea, 0x277477, 0x37b1b6, 0x143a3c];
    let mut distinct = std::collections::HashSet::new();
    for frame in 0..FRAMES {
        let mut count = 0;
        let mut bottom = 0;
        for y in 0..28 {
            for x in 0..20 {
                let a = pixels[y * WIDTH + frame * 20 + x];
                let b = pixels[(y + 28) * WIDTH + frame * 20 + 19 - x];
                assert_eq!(a, b);
                if a != 0 {
                    count += 1;
                    bottom = bottom.max(y);
                    assert_eq!(a >> 24, 255);
                    assert!(!backdrop.contains(&(a & 0xffffff)));
                    distinct.insert(a);
                }
            }
        }
        assert!(count > 150, "missing Guide pose {frame}");
        assert_eq!(
            bottom, 23,
            "feet move relative to the collision box in pose {frame}"
        );
    }
    assert!(distinct.len() > 20, "source palette detail was lost");
}
#[test]
fn animation_uses_distance_for_walk_jump_for_air_and_action_frames_for_tools() {
    let mut a = Animation::default();
    let mut p = Player {
        x: 100.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    assert_eq!(a.frame(&p, 0.0), 0);
    p.vx = 76.0;
    let first = a.frame(&p, 0.0);
    assert!((2..16).contains(&first));
    p.x += 5.0;
    assert_ne!(a.frame(&p, 0.0), first);
    let still = a.frame(&p, 0.0);
    assert_eq!(
        still,
        a.frame(&p, 0.0),
        "rendering extra frames must not speed up walking"
    );
    p.grounded = false;
    p.vy = -100.0;
    assert_eq!(a.frame(&p, 0.0), 1);
    assert!((16..20).contains(&a.frame(&p, 0.15)));
    p.grounded = true;
    p.vx = 0.0;
    p.vy = 0.0;
    assert_eq!(a.frame(&p, 0.0), 0);
}

#[test]
fn movement_turns_the_actor_and_held_fire_overrides_movement_without_cursor_hover_turns() {
    use strata_native::actor::Facing;
    let mut f = Facing::default();
    f.update(-1, false, 100.0);
    assert!(!f.right);
    f.update(0, false, 200.0);
    assert!(!f.right, "hover turned idle actor");
    f.update(1, false, -100.0);
    assert!(f.right, "keyboard did not override passive cursor");
    f.update(1, true, -100.0);
    assert!(!f.right && f.aiming, "first shot did not face backwards");
    f.update(1, true, 100.0);
    assert!(f.right, "held shot did not track aim");
    f.update(-1, false, 100.0);
    assert!(
        !f.right && !f.aiming,
        "movement did not resume after releasing fire"
    );
    f.aim(100.0);
    assert!(
        f.right,
        "press event must turn before the next simulation tick"
    );
    f.aim(0.0);
    assert!(f.right, "vertical aim must keep the last side");
}
#[test]
fn saved_facing_restores_direction_but_does_not_keep_a_pressed_mouse_button() {
    use strata_native::{save::Snapshot, simulation::Simulation};
    let mut s = Simulation::new(137);
    s.facing.update(1, true, -10.0);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert!(!restored.facing.right);
    assert!(!restored.facing.aiming);
}
