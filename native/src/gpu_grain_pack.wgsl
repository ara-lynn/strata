struct Particle{motion:vec4<f32>,identity:vec4<u32>};
struct RenderParticle{data:vec4<f32>,motion:vec4<f32>};
@group(0) @binding(0) var<storage,read> states:array<Particle>;
@group(0) @binding(1) var<storage,read_write> output:array<RenderParticle>;
@group(0) @binding(2) var<uniform> p:vec4<u32>;
@compute @workgroup_size(64)
fn pack(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.y{return;}
 let a=states[id.x];var b=RenderParticle(vec4<f32>(-100000,-100000,65535,0),vec4<f32>(0));
 if a.identity.y!=0u{b=RenderParticle(vec4<f32>(a.motion.xy,f32(a.identity.x),f32(a.identity.w)),vec4<f32>(a.motion.zw,0,0));}
 output[p.x+id.x]=b;
}
