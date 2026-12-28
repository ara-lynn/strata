// Shared implicit drag. Caller supplies solver units and a velocity limit.
fn flow_delta_velocity(v:vec2<f32>,field:vec3<f32>,k_dt:f32,limit:f32)->vec2<f32> {
    if field.z<=0.0||k_dt<=0.0{return vec2<f32>(0);}
    let strength=k_dt*field.z;let blend=strength/(1.0+strength);
    return clamp(v+(field.xy-v)*blend,vec2<f32>(-limit),vec2<f32>(limit))-v;
}
