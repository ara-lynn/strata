// Finite-difference gravity/capillary surface response. Parameters are supplied
// by the fluid adapter; this helper has no material IDs or game catalog access.
fn surface_acceleration(height:f32,near:vec2<f32>,far:vec2<f32>,links:vec2<f32>,gravity:f32,capillary:f32,restoring:f32)->f32 {
    let lap=dot(near-vec2<f32>(height),links);
    // Squaring the graph Laplacian needs the neighbours' actual degrees.
    // Missing edges contribute nothing, including at shallow disconnected nodes.
    let adjacent_lap=far-2.0*near+vec2<f32>(height);
    let fourth=dot(adjacent_lap-vec2<f32>(lap),links);
    return gravity*lap-capillary*fourth-restoring*height;
}
// Local zero-area pulse: raised shoulders do not create a water-volume source.
fn surface_pulse(x:f32)->f32 {return (1.0-x*x)*exp(-x*x*0.5);}
