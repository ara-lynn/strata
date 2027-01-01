// Smooth finite-support falloff. No world axes, materials or game identities.
fn smooth_light_weight(distance:f32,radius:f32)->f32 {
    let weight=1.0-smoothstep(0.0,radius,max(0.0,distance));
    return weight*weight;
}
