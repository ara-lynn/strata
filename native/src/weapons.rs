#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Weapon {
    Launcher,
    Grenade,
    MachineGun,
    Flamethrower,
    Shovel,
    Pickaxe,
    Dynamite,
    Freezer,
    GravityGun,
}
impl Weapon {
    pub const ALL: [Self; 9] = [
        Self::Launcher,
        Self::Grenade,
        Self::MachineGun,
        Self::Flamethrower,
        Self::Shovel,
        Self::Pickaxe,
        Self::Dynamite,
        Self::Freezer,
        Self::GravityGun,
    ];
    pub fn name(self) -> String {
        crate::game_data::live().weapons[self as usize].name.clone()
    }
    pub fn cooldown(self) -> f32 {
        crate::game_data::live().weapons[self as usize].cooldown
    }
    pub fn blast_radius(self) -> f32 {
        crate::game_data::live().weapons[self as usize].blast_radius
    }
    pub fn projectile(self) -> (f32, f32) {
        let data = crate::game_data::live();
        let w = &data.weapons[self as usize];
        (w.projectile_speed, w.projectile_lifetime)
    }
    pub fn cycle(self, delta: i32) -> Self {
        let index = Self::ALL.iter().position(|&x| x == self).unwrap() as i32;
        Self::ALL[(index + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Shot {
    #[serde(default)]
    pub barrel: Option<[f32; 2]>,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub kind: Weapon,
    pub target: Option<u32>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Charge {
    pub x: f32,
    pub y: f32,
}
pub struct Spark {
    pub water_id: u32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub kind: u8,
}
/// Additional impulse for larger charges; existing launcher/bullet blasts stay unchanged.
pub fn blast_impulse(radius: f32) -> f32 {
    crate::game_data::live().blast_impulse.scale(radius)
}
