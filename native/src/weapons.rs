#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Weapon {
    Launcher,
    Grenade,
    MachineGun,
    Flamethrower,
    Shovel,
    Pickaxe,
    Dynamite,
}
impl Weapon {
    pub const ALL: [Self; 7] = [
        Self::Launcher,
        Self::Grenade,
        Self::MachineGun,
        Self::Flamethrower,
        Self::Shovel,
        Self::Pickaxe,
        Self::Dynamite,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Launcher => "Ракетница",
            Self::Grenade => "Граната",
            Self::MachineGun => "Автомат",
            Self::Flamethrower => "Огнемёт",
            Self::Shovel => "Лопата",
            Self::Pickaxe => "Кирка",
            Self::Dynamite => "Динамит",
        }
    }
    pub fn cooldown(self) -> f32 {
        match self {
            Self::Launcher => 0.65,
            Self::Grenade => 0.7,
            Self::MachineGun => 0.085,
            Self::Flamethrower => 0.016,
            Self::Shovel => 0.22,
            Self::Pickaxe => 0.3,
            Self::Dynamite => 0.45,
        }
    }
    pub fn cycle(self, delta: i32) -> Self {
        let index = Self::ALL.iter().position(|&x| x == self).unwrap() as i32;
        Self::ALL[(index + delta).rem_euclid(7) as usize]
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
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub kind: u8,
}
