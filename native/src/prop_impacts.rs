//! Game damage from physical contacts; collision detection remains Rapier's job.
use crate::{
    kikimora::Kikimoras,
    physics::{PX, Physics},
};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub min_speed: f32,
    pub damage_per_energy: f32,
    pub max_damage: f32,
    pub push_scale: f32,
    pub max_push: f32,
    pub cooldown_ticks: u64,
}
impl Default for Settings {
    fn default() -> Self {
        static DATA: std::sync::OnceLock<Settings> = std::sync::OnceLock::new();
        *DATA.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../games/strata/compat/object-impact-v1.json"
            ))
            .expect("object impact defaults")
        })
    }
}
impl Settings {
    pub fn valid(self) -> bool {
        [
            self.min_speed,
            self.damage_per_energy,
            self.max_damage,
            self.push_scale,
            self.max_push,
        ]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
            && self.min_speed <= 1000.0
            && self.damage_per_energy <= 10.0
            && self.max_damage <= 1000.0
            && self.push_scale <= 4.0
            && self.max_push <= 250.0
            && (1..=600).contains(&self.cooldown_ticks)
    }
}
#[derive(Clone, Default)]
pub(crate) struct State {
    props: HashMap<RigidBodyHandle, (u32, Vector, f32)>,
    actors: HashMap<RigidBodyHandle, Vector>,
    recent: HashMap<(u32, u32), u64>,
    pairs: HashSet<(u32, u32)>,
    hits: Vec<(u32, f32, [f32; 2])>,
}
impl Kikimoras {
    pub(crate) fn prepare_prop_impacts(&mut self, physics: &Physics) {
        let s = &mut self.prop_impacts;
        s.props.clear();
        s.actors.clear();
        if self.active.is_empty() {
            return;
        }
        let threshold = crate::catalog::get().object_impact.min_speed / PX;
        for p in &physics.props {
            let Some(b) = physics.scene.bodies.get(p.handle) else {
                continue;
            };
            if p.physics_enabled
                && !p.passable
                && b.is_enabled()
                && b.is_dynamic()
                && b.linvel().length_squared() > threshold * threshold
            {
                s.props.insert(p.handle, (p.id, b.linvel(), b.mass()));
            }
        }
        if s.props.is_empty() {
            return;
        }
        for a in &self.active {
            if !a.corpse {
                if let Some(b) = physics.scene.bodies.get(a.body) {
                    s.actors.insert(a.body, b.linvel());
                }
            }
        }
    }
    pub(crate) fn resolve_prop_impacts(&mut self, physics: &Physics, tick: u64) {
        let cfg = crate::catalog::get().object_impact;
        let s = &mut self.prop_impacts;
        s.recent
            .retain(|_, last| tick.saturating_sub(*last) < cfg.cooldown_ticks);
        s.pairs.clear();
        s.hits.clear();
        for a in &self.active {
            if a.corpse {
                continue;
            }
            let Some(enemy) = physics.scene.bodies.get(a.body) else {
                continue;
            };
            let Some(&enemy_v) = s.actors.get(&a.body) else {
                continue;
            };
            for &h in enemy.colliders() {
                for pair in physics.scene.narrow_phase.contact_pairs_with(h) {
                    let other = if pair.collider1 == h {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    let Some(c) = physics.scene.colliders.get(other) else {
                        continue;
                    };
                    if c.is_sensor() {
                        continue;
                    }
                    let Some((id, v, mass)) = c.parent().and_then(|h| s.props.get(&h)).copied()
                    else {
                        continue;
                    };
                    let key = (a.id, id);
                    if s.recent.contains_key(&key) || s.pairs.contains(&key) {
                        continue;
                    }
                    let mut strongest = 0.0_f32;
                    let mut push = [0.0; 2];
                    for manifold in pair.manifolds() {
                        // One-way trunks permit actors through their sides, but a fast
                        // thrown trunk still strikes them on geometric contact.
                        if manifold.data.solver_contacts.is_empty()
                            && !manifold.points.iter().any(|point| point.dist <= 0.0)
                        {
                            continue;
                        }
                        let normal =
                            manifold.data.normal * if pair.collider1 == h { -1.0 } else { 1.0 };
                        let closing = (v - enemy_v).dot(normal).max(0.0);
                        let energy = crate::engine::impact::energy(
                            mass,
                            enemy.mass(),
                            closing,
                            cfg.min_speed / PX,
                        );
                        let damage = (energy * cfg.damage_per_energy).min(cfg.max_damage);
                        if damage > strongest {
                            strongest = damage;
                            let speed =
                                (closing * mass / (mass + enemy.mass()) * PX * cfg.push_scale)
                                    .min(cfg.max_push);
                            push = [normal.x * speed, normal.y * speed];
                        }
                    }
                    if strongest > 0.0 {
                        s.pairs.insert(key);
                        s.recent.insert(key, tick);
                        s.hits.push((a.id, strongest, push));
                    }
                }
            }
        }
        // Keep the reused allocation; damage also queues species-specific hit effects.
        for i in 0..self.prop_impacts.hits.len() {
            let (id, damage, push) = self.prop_impacts.hits[i];
            self.damage(id, damage, push);
        }
        self.prop_impacts.hits.clear();
    }
}
