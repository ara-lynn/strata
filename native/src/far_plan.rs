//! Independent map objects for the far plane. No rigid bodies or simulation IDs.
use crate::{
    editor::{Asset, ObjectSpec},
    fracture::Raster,
    noise::Noise,
    terrain::Terrain,
    vegetation::Forest,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
pub const PARALLAX: f32 = 0.78;
pub fn camera_origin(camera: [f32; 2]) -> [f32; 2] {
    crate::camera::origin(camera).map(|v| (v * PARALLAX).floor())
}
/// Convert an ordinary map-pointer coordinate into the independently scrolled plane.
pub fn map_to_plane(point: [f32; 2], camera: [f32; 2]) -> [f32; 2] {
    let near = crate::camera::origin(camera);
    let far = camera_origin(camera);
    [point[0] - near[0] + far[0], point[1] - near[1] + far[1]]
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FarObject {
    /// Coordinates on the parallax plane, not on the collision map.
    pub position: [i32; 2],
    pub spec: ObjectSpec,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FarGround {
    pub points: Vec<[i32; 2]>,
}
impl FarGround {
    pub fn height(&self, x: i32) -> Option<i32> {
        let first = self.points.first()?;
        let last = self.points.last()?;
        if x < first[0] || x > last[0] {
            return None;
        }
        let i = self.points.partition_point(|p| p[0] < x);
        if i == 0 {
            return Some(first[1]);
        }
        if i == self.points.len() {
            return Some(last[1]);
        }
        let a = self.points[i - 1];
        let b = self.points[i];
        Some(
            a[1] + ((b[1] - a[1]) as f32 * (x - a[0]) as f32 / (b[0] - a[0]).max(1) as f32).round()
                as i32,
        )
    }
    fn generate(terrain: &Terrain, objects: &[FarObject]) -> Self {
        let end = (crate::terrain::WIDTH as f32 * PARALLAX) as i32;
        let mut xs: Vec<_> = (0..=end).step_by(8).chain(std::iter::once(end)).collect();
        // Explicit root knots guarantee contact even between the regular samples.
        xs.extend(
            objects
                .iter()
                .map(|o| o.position[0])
                .filter(|&x| x >= 0 && x <= end),
        );
        xs.sort_unstable();
        xs.dedup();
        let points = xs
            .into_iter()
            .map(|x| {
                let mut y = (terrain.background_surface((x as f32 / PARALLAX).round() as i32)
                    as f32
                    * PARALLAX) as i32
                    + 24;
                for o in objects {
                    let footprint = if o.spec.asset.plant() {
                        (o.spec.width as i32 / 12).max(4)
                    } else {
                        (o.spec.width as i32 / 2).max(4)
                    };
                    if (x - o.position[0]).abs() <= footprint {
                        y = y.min(o.position[1] - 1);
                    }
                }
                [x, y]
            })
            .collect();
        Self { points }
    }
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FarPlan {
    #[serde(default)]
    pub ground: Option<FarGround>,
    pub generated: bool,
    pub revision: u64,
    pub objects: Vec<FarObject>,
}
impl FarPlan {
    pub fn ensure(&mut self, terrain: impl std::borrow::Borrow<Terrain>) {
        let terrain = terrain.borrow();
        if self.generated {
            // Upgrade maps made before the far plane acquired its own terrain.
            if self.ground.is_none() {
                self.ground = Some(FarGround::generate(terrain, &self.objects));
                self.revision = self.revision.wrapping_add(1);
            }
            return;
        }
        self.generated = true;
        let n = Noise(terrain.seed);
        for site in Forest::new(terrain.seed).sites {
            if terrain.island.is_some()
                && (!terrain.forest_at(site.x) || terrain.hydrology.surface_line(site.x).is_some())
            {
                continue;
            }

            if n.sample(site.x as f64 * 0.0009, 81.0) <= -0.12
                && !(terrain.island.is_some() && terrain.forest_at(site.x))
            {
                continue;
            }
            let shrub = site.height < 80;
            let height = (site.height as f32 * 0.68) as u32;
            let asset = if shrub {
                Asset::Shrub
            } else if crate::vegetation::tree_species(site.seed)
                == crate::vegetation::TreeSpecies::Spruce
            {
                Asset::Spruce
            } else {
                Asset::Tree
            };
            let spec = ObjectSpec {
                asset,
                height,
                width: if shrub {
                    height * 2
                } else {
                    (height as f32 * 0.62) as u32
                },
                seed: site.seed,
                shape: crate::vegetation::tree_shape(site.seed, site.height) as u8,
                physics_enabled: false,
                destructible: false,
                plane: -2,
                ..Default::default()
            };
            self.objects.push(FarObject {
                position: [
                    (site.x as f32 * PARALLAX) as i32,
                    (terrain.background_surface(site.x) as f32 * PARALLAX) as i32 + 24,
                ],
                spec,
            });
        }
        let n = Noise(terrain.seed ^ 0xb047);
        for sector in 0..64 {
            let x = if sector == 0 {
                300
            } else {
                sector * 256 + 80 + (n.hash(sector, 0) % 100) as i32
            };
            let seed = n.hash(sector, 1);
            let cliff = seed.is_multiple_of(4);
            let spec = ObjectSpec {
                asset: if cliff { Asset::Cliff } else { Asset::Boulder },
                width: if cliff {
                    70 + seed % 55
                } else {
                    22 + seed % 32
                },
                height: if cliff {
                    50 + n.hash(sector, 2) % 60
                } else {
                    16 + n.hash(sector, 2) % 24
                },
                seed,
                plane: -2,
                physics_enabled: false,
                destructible: false,
                ..Default::default()
            };
            self.objects.push(FarObject {
                position: [
                    (x as f32 * PARALLAX) as i32,
                    (terrain.background_surface(x) as f32 * PARALLAX) as i32 + 26,
                ],
                spec,
            });
        }
        self.objects.sort_by_key(|o| o.position[1]);
        self.ground = Some(FarGround::generate(terrain, &self.objects));
        self.revision = self.revision.wrapping_add(1);
    }
}
/// Worker-owned raster cache: each detailed tree/rock is generated once, then
/// baked into adjacent tiles. The render thread never builds geometry.
#[derive(Default)]
pub struct Baker {
    rasters: HashMap<usize, Raster>,
}
impl Baker {
    pub fn tile(&mut self, plan: &FarPlan, key: [i32; 2]) -> Vec<u32> {
        let origin = key.map(|v| v * 128);
        let mut pixels = vec![0; 128 * 128];
        if let Some(ground) = &plan.ground {
            let noise = Noise(0xefa47);
            for x in 0..128 {
                let wx = origin[0] + x as i32;
                let Some(height) = ground.height(wx) else {
                    continue;
                };
                for y in (height - origin[1]).clamp(0, 128) as usize..128 {
                    let depth = origin[1] + y as i32 - height;
                    let detail =
                        noise.hash(wx.div_euclid(4), (origin[1] + y as i32).div_euclid(3)) % 7;
                    let c = if depth < 2 {
                        0x56664a
                    } else if depth < 7 {
                        0x4f5547
                    } else {
                        0x424a44
                    };
                    let c = c + detail * 0x010101;
                    // A separate tag allows the ground to share the object's atmosphere.
                    pixels[y * 128 + x] =
                        ((c >> 16) & 255) | (c & 0xff00) | ((c & 255) << 16) | 0xfe000000;
                }
            }
        }
        for (id, o) in plan.objects.iter().enumerate() {
            // Generators may extend a crown slightly above the nominal height.
            if o.position[0] + (o.spec.width as i32) < origin[0]
                || o.position[0] - (o.spec.width as i32) > origin[0] + 128
                || o.position[1] + 24 < origin[1]
                || o.position[1] - (o.spec.height as i32) - 128 > origin[1] + 128
            {
                continue;
            }
            if self.rasters.len() > 64 {
                self.rasters.clear();
            }
            if let std::collections::hash_map::Entry::Vacant(e) = self.rasters.entry(id)
                && let Some(r) = o.spec.raster(o.position)
            {
                e.insert(r);
            }
            let Some(r) = self.rasters.get(&id) else {
                continue;
            };
            let x0 = (origin[0] - r.origin[0]).max(0) as usize;
            let y0 = (origin[1] - r.origin[1]).max(0) as usize;
            let x1 = (origin[0] + 128 - r.origin[0]).clamp(0, r.width as i32) as usize;
            let y1 = (origin[1] + 128 - r.origin[1]).clamp(0, r.height as i32) as usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = y * r.width + x;
                    if r.cells[i] == 0 {
                        continue;
                    }
                    let c = r.colors.get(i).copied().unwrap_or(0x68766b);
                    let xx = (r.origin[0] + x as i32 - origin[0]) as usize;
                    let yy = (r.origin[1] + y as i32 - origin[1]) as usize;
                    pixels[yy * 128 + xx] =
                        ((c >> 16) & 255) | (c & 0xff00) | ((c & 255) << 16) | 0xff000000;
                }
            }
        }
        pixels
    }
}
