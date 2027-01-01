// Generic RGBA height -> normal cache. RGB zero is the invalid-sample mask.
@group(0) @binding(0) var heights:texture_2d<f32>;
@group(0) @binding(1) var normals:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(2) var<uniform> params:vec4<f32>;
fn height_at(q:vec2<i32>,fallback:f32)->f32 {
    let at=clamp(q,vec2<i32>(0),vec2<i32>(textureDimensions(heights))-vec2<i32>(1));
    let h=textureLoad(heights,at,0);
    // Missing geometry is not a black height cliff. The caller supplies its macro contour.
    return select(fallback,h.a,any(h.rgb>vec3<f32>(0)));
}
@compute @workgroup_size(8,8)
fn height_normal(@builtin(global_invocation_id) id:vec3<u32>) {
    if any(id.xy>=textureDimensions(heights)){return;}
    let q=vec2<i32>(id.xy);let h=textureLoad(heights,q,0);
    var value=vec4<f32>(0.5,0.5,1.0,0.0);
    if any(h.rgb>vec3<f32>(0)) {
        let gradient=vec2<f32>(height_at(q+vec2<i32>(1,0),h.a)-height_at(q-vec2<i32>(1,0),h.a),
            height_at(q+vec2<i32>(0,1),h.a)-height_at(q-vec2<i32>(0,1),h.a))*params.x;
        let normal=normalize(vec3<f32>(-gradient,1.0));
        value=vec4<f32>(normal*0.5+0.5,clamp(length(gradient)*0.8,0.0,1.0));
    }
    textureStore(normals,q,value);
}
