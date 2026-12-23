// Port of stone-texture.js. Integer hashing and world coordinates retain the
// same beds/folds/fissures after chunk changes and rigid-body fragmentation.
fn rock_hash(p:vec2<i32>)->u32 {
    var h=u32(p.x)*374761393u^u32(p.y)*668265263u;
    h=(h^(h>>13u))*1274126177u;return h^(h>>16u);
}
fn stone_noise(p:vec2<f32>)->f32 {
    let a=vec2<i32>(floor(p));let f=fract(p);let t=f*f*(3.0-2.0*f);
    let n=vec4<f32>(f32(rock_hash(a)&255u),f32(rock_hash(a+vec2<i32>(1,0))&255u),
        f32(rock_hash(a+vec2<i32>(0,1))&255u),f32(rock_hash(a+vec2<i32>(1,1))&255u))/127.5-1.0;
    return mix(mix(n.x,n.y,t.x),mix(n.z,n.w,t.x),t.y);
}
fn stone_detail(mat:u32,p:vec2<f32>)->vec2<f32> {
    let broad=stone_noise(p*vec2<f32>(0.025,0.033));
    let warp=stone_noise(p*vec2<f32>(0.055,0.026)+vec2<f32>(17,-9));
    let grain=f32(rock_hash(vec2<i32>(floor(p)))&31u)/31.0-0.5;
    var shade=0.0;var vein=0.0;
    if mat==1u {
        let bed=stone_noise(vec2<f32>(p.x*0.022,(p.y+warp*5.0)*0.21));
        shade=floor(bed*4.0)/4.0*0.12+broad*0.1+grain*0.045;vein=select(0.0,0.7,bed< -0.6);
    } else if mat==6u {
        let fold=stone_noise(vec2<f32>(p.x*0.018+warp*0.15,p.y*0.13));
        shade=broad*0.08+fold*0.1+grain*0.015;vein=select(0.0,0.45,fold< -0.72);
    } else {
        let fissure=stone_noise(p*vec2<f32>(0.075,0.095)+vec2<f32>(warp*0.7,0));
        shade=broad*0.15+warp*0.08+grain*0.035;
        vein=select(0.0,1.0,abs(fissure-0.15)<0.045&&broad>0.05);
        if stone_noise(p*vec2<f32>(0.30,0.27)+vec2<f32>(9,0))>0.55 {shade+=0.06;}
    }
    return vec2<f32>(shade,vein);
}
fn rock_albedo(mat:u32,p:vec2<f32>)->vec3<f32> {
    let detail=stone_detail(mat,p);
    let grain=(f32(rock_hash(vec2<i32>(floor(p)))%19u)-9.0)/255.0;
    return max(vec3<f32>(0),palette(mat)*(1.0+detail.x*0.9)+grain-detail.y*0.0275);
}
fn rock_normal(mat:u32,p:vec2<f32>)->vec3<f32> {
    let h=stone_detail(mat,p).x;
    let dx=stone_detail(mat,p+vec2<f32>(2,0)).x-h;
    let dy=stone_detail(mat,p+vec2<f32>(0,2)).x-h;
    return normalize(vec3<f32>(-dx*5.0,-dy*5.0,0.85));
}
