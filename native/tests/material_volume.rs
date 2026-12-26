//! Count material units across every authoritative representation, not mirror caches.
use strata_native::{
    physics::{BodyKind, Physics},
    simulation::Simulation,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 220.0);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 240..300 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    s
}
fn units(s: &Simulation, family: u8) -> usize {
    let cat = strata_native::catalog::get();
    let is = |m: u8| m != 0 && cat.material(m).debris == family;
    let world = s
        .world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| is(m)).count())
        .sum::<usize>();
    let bodies = s
        .physics
        .saved_props()
        .iter()
        .map(|p| {
            p.raster.as_ref().map_or_else(
                || {
                    if matches!(
                        p.kind,
                        BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
                    ) && is(8)
                    {
                        (p.size[0] as usize) * (p.size[1] as usize)
                    } else {
                        0
                    }
                },
                |r| {
                    r.clone()
                        .unpack()
                        .unwrap()
                        .cells
                        .iter()
                        .filter(|&&m| is(m))
                        .count()
                },
            )
        })
        .sum::<usize>();
    // Stored rock masks index cells already counted in `world`, not a second owner.
    world
        + bodies
        + s.grains.iter().filter(|g| is(g.mat)).count()
        + s.physics
            .debris_store
            .grains
            .values()
            .map(|v| v.iter().filter(|g| is(g.mat)).count())
            .sum::<usize>()
        + s.physics
            .released_pixels
            .iter()
            .filter(|g| is(g.mat))
            .count()
        + if family == 21 {
            s.snow.flakes.len()
                + s.snow.caps.iter().map(|c| c.units as usize).sum::<usize>()
                + s.snow.player_coat.len()
        } else {
            0
        }
}
fn lost_family(report: &strata_native::blast_residue::Report, family: u8) -> usize {
    let cat = strata_native::catalog::get();
    (0..=255u8)
        .filter(|&m| cat.material(m).debris == family)
        .map(|m| report.lost(m) as usize)
        .sum()
}
fn check_yield(report: &strata_native::blast_residue::Report) {
    let cat = strata_native::catalog::get();
    for mat in 0..=255u8 {
        let r = cat.material(mat).blast_residue;
        assert_eq!(
            report.kept(mat) as u64,
            report.created(mat) as u64 * r.numerator as u64 / r.denominator as u64
        );
    }
}
#[test]
fn explosions_apply_configured_residue_yield_and_settling_preserves_the_rest() {
    for mat in [3, 4, 5, 7, 21] {
        let mut s = arena();
        for y in 210..240 {
            for x in 130..190 {
                s.world.set(x, y, mat);
            }
        }
        let family = strata_native::catalog::get().material(mat).debris;
        let before = units(&s, family);
        let report = s.blast(160.0, 227.0, 18.0);
        check_yield(&report);
        let lost = lost_family(&report, family);
        assert!(lost > 0);
        let immediate = units(&s, family);
        for _ in 0..480 {
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        }
        let settled = units(&s, family);
        println!("material={mat} before={before} immediate={immediate} settled={settled}");
        assert_eq!(
            immediate + lost,
            before,
            "unaccounted explosion change: {mat}"
        );
        assert_eq!(
            settled + lost,
            before,
            "settling changes retained material: {mat}"
        );
    }
}
#[test]
fn tree_and_rock_residue_accounts_for_intact_pieces_and_configured_loss() {
    use strata_native::{
        outcrops::{RockForm, RockPlane, rock_raster},
        vegetation::{TreeShape, tree_raster_variant},
    };
    for family in [8, 4] {
        let mut s = arena();
        if family == 8 {
            s.physics
                .make_tree(
                    tree_raster_variant(160, 239, 150, 137, TreeShape::Forked, false),
                    [160.0, 239.0],
                    false,
                )
                .unwrap();
        } else {
            s.physics
                .make_outcrop(
                    rock_raster([160, 240], 60, 70, 137, RockForm::Boulder),
                    RockPlane::Actor,
                    true,
                )
                .unwrap();
        }
        let before = units(&s, family);
        let report = s.blast(160.0, 218.0, 24.0);
        check_yield(&report);
        let mut lost = lost_family(&report, family);
        let immediate = units(&s, family);
        for tick in 0..480 {
            if tick == 120 || tick == 240 {
                let report = s.blast(160.0, 225.0, 24.0);
                check_yield(&report);
                lost += lost_family(&report, family);
            }
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        }
        let settled = units(&s, family);
        println!("family={family} before={before} immediate={immediate} settled={settled}");
        assert!(immediate <= before);
        assert_eq!(settled + lost, before, "unaccounted source pixel change");
    }
}

#[test]
fn a_fully_destroyed_loose_sample_keeps_two_thirds_and_old_grains_are_not_trimmed_again() {
    for mat in [3, 21] {
        let mut s = arena();
        for y in 210..240 {
            for x in 130..190 {
                s.world.set(x, y, mat);
            }
        }
        let report = s.blast(160.0, 225.0, 60.0);
        assert_eq!(report.created(mat), 1800);
        assert_eq!(report.kept(mat), 1200);
        assert_eq!(units(&s, mat), 1200);
        let again = s.blast(160.0, 225.0, 60.0);
        assert_eq!(again.created(mat), 0);
        assert_eq!(
            units(&s, mat),
            1200,
            "existing airborne residue was reduced twice"
        );
    }
}

#[test]
fn fully_destroyed_wood_uses_the_same_yield_as_loose_soil() {
    use strata_native::fracture::Raster;
    let mut s = arena();
    s.physics
        .make_tree(
            Raster {
                width: 20,
                height: 20,
                origin: [150, 220],
                cells: vec![8; 400],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            [160.0, 239.0],
            false,
        )
        .unwrap();
    assert_eq!(units(&s, 8), 400);
    let report = s.blast(160.0, 230.0, 40.0);
    assert_eq!(report.created(8), 400);
    assert_eq!(report.kept(8), 266);
    assert_eq!(units(&s, 8), 266);
}
