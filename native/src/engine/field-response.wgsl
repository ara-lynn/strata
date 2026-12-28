fn field_acceleration(basis:vec4<f32>,magnetic:f32)->vec2<f32> {
    let a=basis.xy+basis.zw*magnetic;let speed=length(a);
    return a*min(1.0,6000.0/max(speed,0.0000001));
}
