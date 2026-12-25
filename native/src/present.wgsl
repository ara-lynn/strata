@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(2) var glow:texture_2d<f32>;
struct Presentation {size:vec4<f32>,viewport:vec4<f32>};
@group(0) @binding(1) var<uniform> p:Presentation;
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4<f32> {
    let uv=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));
    return vec4<f32>(uv*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1);
}
@fragment fn fragment(@builtin(position) pos:vec4<f32>)->@location(0) vec4<f32> {
    let scale=max(1.0,floor(min(p.viewport.z/400.0,p.viewport.w/300.0)));
    let offset=p.viewport.xy+floor((p.viewport.zw-vec2<f32>(400,300)*scale)*0.5);
    let pixel=vec2<i32>(floor((pos.xy-offset)/scale));
    if any(pixel<vec2<i32>(0))||any(pixel>=vec2<i32>(400,300)){return vec4<f32>(0.001,0.002,0.003,1);}
    let base=textureLoad(scene,pixel,0);
    if p.size.z<0.5{return base;}
    let halo=textureLoad(glow,pixel,0).rgb;
    return vec4<f32>(base.rgb+halo*0.9,base.a);
}
