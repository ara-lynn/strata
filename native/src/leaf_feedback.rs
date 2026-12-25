#[derive(Clone, Copy)]
pub struct LeafSample {
    pub position: [i32; 2],
    pub surface: f32,
    pub flow: [f32; 2],
}
