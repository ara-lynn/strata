//! Material/role blueprints shared by generation and future construction tools.
use crate::{
    fracture::{Raster, Voxel},
    physics::Physics,
    simulation::Player,
    terrain::WIDTH,
    world::World,
};
use std::collections::{HashMap, VecDeque};
pub const TARGET: u32 = 0x8000_0000;
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Plane {
    Foreground,
    Background,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Door {
    pub rect: [usize; 4],
    pub open: bool,
    pub cells: Vec<usize>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Blueprint {
    pub width: usize,
    pub height: usize,
    pub floor: usize,
    pub structure: Vec<u8>,
    pub back: Vec<u8>,
    pub facade: Vec<u8>,
    pub doors: Vec<Door>,
    pub plane: Plane,
}
impl Blueprint {
    pub fn house(
        width: usize,
        wall_height: usize,
        wall: u8,
        slab: u8,
        plane: Plane,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (48..=192).contains(&width)
                && (30..=100).contains(&wall_height)
                && matches!(wall, 2 | 8)
                && matches!(slab, 2 | 8),
            "invalid house blueprint"
        );
        let height = wall_height + 19;
        let floor = height - 3;
        let mut p = Self {
            width,
            height,
            floor,
            structure: vec![0; width * height],
            back: vec![0; width * height],
            facade: vec![0; width * height],
            doors: Vec::new(),
            plane,
        };
        for x in 0..width {
            let roof = ((x as f32 - (width - 1) as f32 * 0.5).abs() / ((width - 1) as f32 * 0.5)
                * 13.0)
                .round() as usize;
            for y in roof..roof + 4 {
                p.structure[y * width + x] = slab;
            }
            if x >= 4 && x < width - 4 {
                for y in roof + 4..floor {
                    p.back[y * width + x] = wall;
                    p.facade[y * width + x] = wall;
                }
                for y in floor..height {
                    p.structure[y * width + x] = slab;
                }
            }
        }
        for x0 in [4, width - 8] {
            for y in 16..floor {
                for x in x0..x0 + 4 {
                    p.structure[y * width + x] = wall;
                }
            }
        }
        let rects = if plane == Plane::Foreground {
            vec![[4, floor - 25, 4, 25], [width - 8, floor - 25, 4, 25]]
        } else {
            vec![[width / 2 - 5, floor - 25, 10, 25]]
        };
        for rect in rects {
            let mut cells = Vec::new();
            for y in rect[1]..rect[1] + rect[3] {
                for x in rect[0]..rect[0] + rect[2] {
                    let i = y * width + x;
                    cells.push(i);
                    if plane == Plane::Foreground {
                        p.structure[i] = 0;
                        p.back[i] = 0;
                        p.facade[i] = 0;
                    } else {
                        p.facade[i] = 0;
                        p.back[i] = 0;
                    }
                }
            }
            p.doors.push(Door {
                rect,
                open: plane == Plane::Background,
                cells,
            });
        }
        Ok(p)
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct House {
    pub x: i32,
    pub y: i32,
    pub plan: Blueprint,
    pub ruined: bool,
    pub entered: bool,
    pub written: bool,
    pub revision: u64,
}
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Buildings {
    pub houses: Vec<House>,
    pub central_placed: bool,
}
impl House {
    pub fn index(&self, x: f32, y: f32) -> Option<usize> {
        let x = x.floor() as i32 - self.x;
        let y = y.floor() as i32 - self.y;
        (x >= 0 && y >= 0 && x < self.plan.width as i32 && y < self.plan.height as i32)
            .then_some(y.max(0) as usize * self.plan.width + x.max(0) as usize)
    }
    fn point(&self, i: usize) -> (i32, i32) {
        (
            self.x + (i % self.plan.width) as i32,
            self.y + (i / self.plan.width) as i32,
        )
    }
    fn door_mat(&self, i: usize) -> u8 {
        if self
            .plan
            .doors
            .iter()
            .any(|d| d.cells.contains(&i) && (!d.open || self.plan.plane == Plane::Background))
        {
            8
        } else {
            0
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> bool {
        self.index(x, y).is_some_and(|i| {
            self.plan.structure[i] != 0 || self.plan.back[i] != 0 || self.door_mat(i) != 0
        })
    }
    fn write_structure(&mut self, world: &mut World, active: bool) {
        for i in 0..self.plan.structure.len() {
            let m = self.plan.structure[i].max(if self.plan.plane == Plane::Foreground {
                self.door_mat(i)
            } else {
                0
            });
            if m == 0 {
                continue;
            }
            let (x, y) = self.point(i);
            if active {
                if world.get(x, y) == Some(0) {
                    world.set(x, y, m);
                }
            } else if world.get(x, y) == Some(m) {
                world.set(x, y, 0);
            }
        }
        self.written = active;
        self.revision += 1;
    }
    pub fn mass(&self) -> usize {
        self.plan
            .structure
            .iter()
            .chain(&self.plan.back)
            .filter(|&&m| m != 0)
            .count()
            + self.plan.doors.iter().map(|d| d.cells.len()).sum::<usize>()
    }
    fn release(&self, physics: &mut Physics, indices: &[usize], material: u8, back: bool) -> bool {
        let points: Vec<_> = indices
            .iter()
            .map(|&i| {
                let (x, y) = self.point(i);
                Voxel {
                    x,
                    y,
                    mat: material,
                }
            })
            .collect();
        let Some(r) = Raster::from_full_voxels(&points) else {
            return false;
        };
        let Some(id) =
            physics.construction_fragment(r, if material == 8 { 2.0 } else { 1.0 }, back)
        else {
            return false;
        };
        physics.kick_fragment(
            id,
            [
                self.x as f32 + self.plan.width as f32 * 0.5,
                self.y as f32 + self.plan.floor as f32,
            ],
        );
        true
    }
    fn begin_ruin(&mut self, world: &mut World, physics: &mut Physics) {
        if self.ruined {
            return;
        }
        self.ruined = true;
        self.entered = false;
        self.plan.facade.fill(0);
        self.write_structure(world, true);
        if self.plan.plane == Plane::Background {
            for n in 0..self.plan.doors.len() {
                let cells = self.plan.doors[n].cells.clone();
                if self.release(physics, &cells, 8, true) {
                    self.plan.doors[n].cells.clear();
                }
            }
        }
        self.revision += 1;
    }
    pub fn ignite(&mut self, world: &mut World, physics: &mut Physics) {
        self.begin_ruin(world, physics);
    }
    pub fn damage(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        position: [f32; 2],
        radius: f32,
        pick: bool,
        wood_only: bool,
    ) -> usize {
        let [x, y] = position;
        let eligible = |m: u8| m != 0 && (!wood_only || m == 8) && (pick || m != 2);
        let overlaps = |i: usize, m: u8| {
            let (px, py) = self.point(i);
            (px as f32 + 0.5 - x).abs() <= radius * if m == 2 { 0.68 } else { 0.92 }
                && (py as f32 + 0.5 - y).abs() <= radius
        };
        if !self
            .plan
            .structure
            .iter()
            .enumerate()
            .chain(self.plan.back.iter().enumerate())
            .any(|(i, &m)| eligible(m) && overlaps(i, m))
            && !self
                .plan
                .doors
                .iter()
                .flat_map(|d| &d.cells)
                .any(|&i| overlaps(i, 8))
        {
            return 0;
        }
        self.begin_ruin(world, physics);
        let mut removed = 0;
        for back in [false, true] {
            let data = if back {
                &self.plan.back
            } else {
                &self.plan.structure
            };
            let mut blocks = HashMap::<(u8, i32, i32), Vec<usize>>::new();
            for (i, &m) in data.iter().enumerate() {
                if !eligible(m) {
                    continue;
                }
                let yy = i / self.plan.width;
                let xx = i % self.plan.width;
                let h = if m == 8 { 5 } else { 7 };
                let w = if m == 8 { 24 } else { 13 };
                let offset = if m == 2 { (yy / h % 2) * 6 } else { 0 };
                blocks
                    .entry((m, (yy / h) as i32, ((xx + offset) / w) as i32))
                    .or_default()
                    .push(i);
            }
            for ((m, _, _), cells) in blocks {
                if !cells.iter().any(|&i| {
                    let (px, py) = self.point(i);
                    (px as f32 + 0.5 - x).abs() <= radius && (py as f32 + 0.5 - y).abs() <= radius
                }) {
                    continue;
                }
                if self.release(physics, &cells, m, back) {
                    for i in cells {
                        let (px, py) = self.point(i);
                        if back {
                            self.plan.back[i] = 0;
                        } else {
                            self.plan.structure[i] = 0;
                            if world.get(px, py) == Some(m) {
                                world.set(px, py, 0);
                            }
                        }
                        removed += 1;
                    }
                }
            }
        }
        for n in 0..self.plan.doors.len() {
            let cells = self.plan.doors[n].cells.clone();
            if cells.iter().any(|&i| {
                let (px, py) = self.point(i);
                (px as f32 - x).abs() <= radius && (py as f32 - y).abs() <= radius
            }) && self.release(physics, &cells, 8, true)
            {
                for &i in &cells {
                    let (px, py) = self.point(i);
                    if self.written && world.get(px, py) == Some(8) {
                        world.set(px, py, 0);
                    }
                }
                removed += cells.len();
                self.plan.doors[n].cells.clear();
            }
        }
        self.revision += 1;
        removed
    }
    fn detach(&mut self, world: &mut World, physics: &mut Physics) {
        let len = self.plan.structure.len();
        let mut seen = vec![false; len];
        let mut queue = VecDeque::new();
        for x in 4..self.plan.width - 4 {
            let i = (self.plan.height - 1) * self.plan.width + x;
            let (wx, wy) = self.point(i);
            if world.solid(wx, wy + 1) && self.plan.structure[i] != 0 {
                seen[i] = true;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            let x = i % self.plan.width;
            for j in [
                i.checked_sub(self.plan.width),
                (i + self.plan.width < len).then_some(i + self.plan.width),
                (x > 0).then(|| i - 1),
                (x + 1 < self.plan.width).then_some(i + 1),
            ]
            .into_iter()
            .flatten()
            {
                if !seen[j] && (self.plan.structure[j] != 0 || self.plan.back[j] != 0) {
                    seen[j] = true;
                    queue.push_back(j);
                }
            }
        }
        if seen
            .iter()
            .enumerate()
            .all(|(i, v)| *v || self.plan.structure[i] == 0 && self.plan.back[i] == 0)
        {
            return;
        }
        self.begin_ruin(world, physics);
        for back in [false, true] {
            let data = if back {
                &self.plan.back
            } else {
                &self.plan.structure
            };
            let mut blocks = HashMap::<(u8, usize, usize), Vec<usize>>::new();
            for (i, &m) in data.iter().enumerate() {
                if m == 0 || seen[i] {
                    continue;
                }
                let y = i / self.plan.width;
                let x = i % self.plan.width;
                let (h, w) = if m == 8 { (5, 24) } else { (7, 13) };
                blocks
                    .entry((m, y / h, (x + if m == 2 { (y / h % 2) * 6 } else { 0 }) / w))
                    .or_default()
                    .push(i);
            }
            for ((m, _, _), cells) in blocks {
                if self.release(physics, &cells, m, back) {
                    for i in cells {
                        let (x, y) = self.point(i);
                        if back {
                            self.plan.back[i] = 0;
                        } else {
                            self.plan.structure[i] = 0;
                            if world.get(x, y) == Some(m) {
                                world.set(x, y, 0);
                            }
                        }
                    }
                }
            }
        }
        self.revision += 1;
    }
}
impl Buildings {
    pub fn place(&mut self, world: &mut World, plan: Blueprint, x: i32, floor: i32) -> usize {
        let y = floor - plan.floor as i32;
        for xx in x + 4..x + plan.width as i32 - 4 {
            let surface = world.terrain.surface(xx);
            for yy in y..floor {
                world.set(xx, yy, 0);
            }
            for yy in floor + 3..=(surface + 3).max(floor + 5) {
                world.set(xx, yy, 2);
            }
        }
        let mut h = House {
            x,
            y,
            plan,
            ruined: false,
            entered: false,
            written: false,
            revision: 1,
        };
        if h.plan.plane == Plane::Foreground {
            h.write_structure(world, true);
        }
        self.houses.push(h);
        self.houses.len() - 1
    }
    pub fn target_at(&self, x: f32, y: f32) -> Option<u32> {
        self.houses
            .iter()
            .enumerate()
            .rev()
            .find(|(_, h)| h.plan.plane == Plane::Background && !h.ruined && h.hit(x, y))
            .map(|(i, _)| TARGET | i as u32)
    }
    pub fn hit_target(&self, id: u32, x: f32, y: f32) -> bool {
        id & TARGET != 0
            && self
                .houses
                .get((id & !TARGET) as usize)
                .is_some_and(|h| h.hit(x, y))
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.houses
            .iter()
            .any(|h| h.index(x as f32, y as f32).is_some())
    }
    pub fn damage(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        position: [f32; 2],
        r: f32,
        pick: bool,
        wood_only: bool,
    ) {
        let [x, y] = position;
        for h in &mut self.houses {
            if x + r >= h.x as f32
                && x - r < (h.x + h.plan.width as i32) as f32
                && y + r >= h.y as f32
                && y - r < (h.y + h.plan.height as i32) as f32
            {
                h.damage(world, physics, [x, y], r, pick, wood_only);
            }
        }
    }
    pub fn interact(&mut self, world: &mut World, player: &Player) {
        for h in &mut self.houses {
            if h.ruined {
                continue;
            }
            for n in 0..h.plan.doors.len() {
                let d = &h.plan.doors[n];
                let x = h.x as f32 + d.rect[0] as f32 + d.rect[2] as f32 * 0.5;
                let y = h.y as f32 + h.plan.floor as f32;
                if (player.x - x).abs() > 14.0
                    || (player.y + 19.0 - y).abs() > 13.0
                    || d.cells.is_empty()
                {
                    continue;
                }
                if h.plan.plane == Plane::Background {
                    h.entered = !h.entered;
                    h.write_structure(world, h.entered);
                } else {
                    if d.open
                        && d.cells.iter().any(|&i| {
                            let (x, y) = h.point(i);
                            x as f32 >= player.x - 4.0
                                && (x as f32) < player.x + 4.0
                                && y as f32 >= player.y
                                && (y as f32) < player.y + 19.0
                                || world.get(x, y) != Some(0)
                        })
                    {
                        return;
                    }
                    let open = !d.open;
                    for &i in &d.cells {
                        let (x, y) = h.point(i);
                        world.set(x, y, if open { 0 } else { 8 });
                    }
                    h.plan.doors[n].open = open;
                    h.revision += 1;
                }
                return;
            }
        }
    }
    pub fn step(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        player: &Player,
        camera: [f32; 2],
        tick: u64,
    ) {
        if !self.central_placed {
            let x = WIDTH / 2 - 48;
            let floor = (x + 4..x + 92)
                .map(|x| world.terrain.surface(x))
                .min()
                .unwrap()
                - 3;
            if (x as f32 - camera[0]).abs() < 600.0
                && (x..x + 96).step_by(31).all(|xx| {
                    world.get(xx, floor - 61).is_some() && world.get(xx, floor + 8).is_some()
                })
            {
                self.place(
                    world,
                    Blueprint::house(96, 42, 2, 8, Plane::Foreground).unwrap(),
                    x,
                    floor,
                );
                self.central_placed = true;
            }
        }
        for h in &mut self.houses {
            if h.x as f32 > camera[0] + 500.0
                || ((h.x + h.plan.width as i32) as f32) < camera[0] - 100.0
            {
                continue;
            }
            if h.written {
                let mut lost = false;
                for i in 0..h.plan.structure.len() {
                    let m = h.plan.structure[i];
                    if m != 0 {
                        let (x, y) = h.point(i);
                        if world.get(x, y).is_some_and(|v| v != m) {
                            h.plan.structure[i] = 0;
                            lost = true;
                            h.revision += 1;
                        }
                    }
                }
                if lost {
                    h.begin_ruin(world, physics);
                }
            }
            if h.plan.plane == Plane::Foreground {
                h.entered = player.x > h.x as f32 + 8.0
                    && player.x < (h.x + h.plan.width as i32 - 8) as f32
                    && player.y + 19.0 > h.y as f32 + 16.0
                    && player.y + 19.0 <= (h.y + h.plan.floor as i32 + 2) as f32;
            } else if h.entered
                && (player.x < h.x as f32 || player.x > (h.x + h.plan.width as i32) as f32)
            {
                h.entered = false;
                if !h.ruined {
                    h.write_structure(world, false);
                }
            }
            if tick.is_multiple_of(12) {
                h.detach(world, physics);
            }
        }
    }
    pub fn texture(&self, index: usize) -> Vec<u8> {
        let mut out = vec![0; 192 * 128 * 4];
        let Some(h) = self.houses.get(index) else {
            return out;
        };
        for i in 0..h.plan.structure.len() {
            let j = ((i / h.plan.width) * 192 + i % h.plan.width) * 4;
            out[j] = h.plan.structure[i];
            out[j + 1] = h.plan.back[i];
            out[j + 2] = h.plan.facade[i];
            out[j + 3] = h.door_mat(i);
        }
        out
    }
}
