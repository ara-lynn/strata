struct SurfaceParams {origin:vec4<i32>,settings:vec4<f32>,heights:array<vec4<f32>,128>};
@group(0) @binding(0) var materials:texture_2d<u32>;
@group(0) @binding(1) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(2) var previous:texture_2d<u32>;
@group(0) @binding(3) var output:texture_storage_2d<rg32uint,write>;
@group(0) @binding(4) var<uniform> p:SurfaceParams;
fn mat(q:vec2<i32>)->u32 {
    if any(q<vec2<i32>(0))||q.x>=16384||q.y>=5120{return 0u;}
    let c=q/128;let tag=tags[(c.y%8)*8+c.x%8];
    if tag.z!=1||any(tag.xy!=c){return 0u;}
    return textureLoad(materials,q%1024,0).r;
}
fn rock(material:u32)->bool{let m=catalog_kind(material);return m==1u||m==2u||m==5u||m==6u||m==10u||m==12u;}
@compute @workgroup_size(8,8)
fn seed(@builtin(global_invocation_id) id:vec3<u32>) {
    if any(id.xy>=vec2<u32>(512)){return;}
    let q=vec2<i32>(id.xy);let world=q+p.origin.xy;let m=mat(world);
    var result=vec2<u32>(0xffffffffu,0u);
    if rock(m) {
        let right=mat(world+vec2<i32>(1,0))==0u;let left=mat(world-vec2<i32>(1,0))==0u;
        let down=mat(world+vec2<i32>(0,1))==0u;let up=mat(world-vec2<i32>(0,1))==0u;
        var n=vec2<f32>(f32(right)-f32(left),f32(down)-f32(up));
        if right||left||down||up {
            // Opposing air neighbours cancel on a one-pixel ledge; it is still a surface.
            if dot(n,n)==0.0 {n=select(vec2<f32>(1,0),vec2<f32>(0,-1),up);}

            let inward=world-vec2<i32>(round(normalize(n)*8.0));
            var left=0;var right=0;
            for(var d=1;d<=22;d++){if !rock(mat(inward-vec2<i32>(d,0))){break;}left=d;}
            for(var d=1;d<=22;d++){if !rock(mat(inward+vec2<i32>(d,0))){break;}right=d;}
            let backing=u32(round(smoothstep(2.0,18.0,f32(min(left,right)))*255.0));
            let normal=vec2<u32>(round((normalize(n)*0.5+0.5)*255.0));
            result=vec2<u32>(id.x|(id.y<<16u),m|(backing<<8u)|(normal.x<<16u)|(normal.y<<24u));
        }
    }
    textureStore(output,q,vec4<u32>(result,0u,0u));
}
@compute @workgroup_size(8,8)
fn jump(@builtin(global_invocation_id) id:vec3<u32>) {
    if any(id.xy>=vec2<u32>(512)){return;}
    let q=vec2<i32>(id.xy);var best=vec2<u32>(0xffffffffu,0u);var distance=1e12;
    let stride=i32(p.settings.x);
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let at=q+vec2<i32>(x,y)*stride;
        if any(at<vec2<i32>(0))||any(at>=vec2<i32>(512)){continue;}
        let candidate=textureLoad(previous,at,0).xy;if candidate.x==0xffffffffu{continue;}
        let point=vec2<i32>(i32(candidate.x&65535u),i32(candidate.x>>16u));
        let delta=vec2<f32>(point-q);let d=dot(delta,delta);
        if d<distance||(d==distance&&candidate.x<best.x) {distance=d;best=candidate;}
    }}
    textureStore(output,q,vec4<u32>(best,0u,0u));
}
