//! Reduced-mass normal impact energy. Units are supplied consistently by the caller.
pub fn energy(mass: f32, target_mass: f32, closing: f32, threshold: f32) -> f32 {
    if closing <= threshold || mass <= 0.0 || target_mass <= 0.0 {
        return 0.0;
    }
    let reduced = mass * target_mass / (mass + target_mass);
    0.5 * reduced * (closing * closing - threshold * threshold)
}
