// Cached sunlight in a sheared, world-anchored grid. One invocation per column.
struct SkyParams {origin:vec4<i32>,sun:vec4<f32>};
@group(0) @binding(0) var<uniform> sky:SkyParams;
@group(0) @binding(1) var<storage,read> surface:array<f32>;
@group(0) @binding(2) var terrain:texture_2d<u32>;
@group(0) @binding(3) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(4) var input:texture_2d<f32>;
@group(0) @binding(5) var output:texture_storage_2d<rgba16float,write>;
fn position(q:vec2<i32>)->vec2<i32>{return sky.origin.xy+vec2<i32>(q.x+i32(floor(f32(q.y)*sky.sun.y)),q.y);}
fn solid(p:vec2<i32>,height:f32)->f32 {
    if p.x<0||p.x>=16384||p.y>=5120{return 1.0;}if p.y<0{return 0.0;}
    let chunk=p/128;let slot=(chunk.y%8)*8+chunk.x%8;let tag=tags[slot];
    if tag.z!=1||any(tag.xy!=chunk){return select(0.0,1.0,f32(p.y)>=height);}
    let m=textureLoad(terrain,p%1024,0).r;
    if catalog_known(m){return catalog_sun_shadow_at(m);}return 1.0;
}
@compute @workgroup_size(64)
fn columns(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=512u{return;}let x=i32(id.x);let height=surface[id.x];
    let first=min(i32(height)-24,sky.origin.y);let start=max(first,sky.origin.y-512);
    var light=select(1.0,0.0,first<start);
    for(var y=start;y<sky.origin.y+512;y++) {
        let local=vec2<i32>(x,y-sky.origin.y);let p=position(local);
        light*=exp(-solid(p,height)*0.82);
        if local.y>=0 {
            // Loaded cells determine occlusion. A removed geological horizon must
            // not leave a height-based attenuation mask in otherwise open air.
            let energy=light;
            textureStore(output,local,vec4<f32>(energy,energy,0,0));
        }
    }
}
fn diffuse(q:vec2<i32>,axis:vec2<i32>,channel:u32,radius:i32)->f32 {
    let center=textureLoad(input,q,0);var total=center[channel];var weights=1.0;
    for(var side=-1;side<=1;side+=2){var blocked=0.0;
        for(var d=1;d<=radius;d++){
            let p=q+axis*d*side;if any(p<vec2<i32>(0))||any(p>=vec2<i32>(512)){break;}
            blocked+=solid(position(p),surface[u32(clamp(p.x,0,511))]);if blocked>4.0{break;}
            let weight=exp(-f32(d*d)/90.0-blocked*0.7);
            total+=textureLoad(input,p,0)[channel]*weight;weights+=weight;
        }
    }
    return total/weights;
}
@compute @workgroup_size(8,8)
fn horizontal(@builtin(global_invocation_id) id:vec3<u32>){if any(id.xy>=vec2<u32>(512)){return;}let q=vec2<i32>(id.xy);let direct=textureLoad(input,q,0).x;textureStore(output,q,vec4<f32>(direct,diffuse(q,vec2<i32>(1,0),0u,16),0,0));}
@compute @workgroup_size(8,8)
fn vertical(@builtin(global_invocation_id) id:vec3<u32>){if any(id.xy>=vec2<u32>(512)){return;}let q=vec2<i32>(id.xy);let direct=textureLoad(input,q,0).x;textureStore(output,q,vec4<f32>(direct,diffuse(q,vec2<i32>(0,1),1u,10),0,0));}
