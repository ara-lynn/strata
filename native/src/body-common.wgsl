struct Rigid {pose:vec4<f32>,shape:vec4<f32>,details:vec4<f32>,art:vec4<f32>,motion:vec4<f32>,construction:vec4<f32>,texture_origin:vec4<f32>,flex_left:vec4<f32>,flex_right:vec4<f32>,foliage_area:vec4<f32>,foliage_motion:vec4<f32>,skeleton:vec4<f32>,glow:vec4<f32>,glow_shape:vec4<f32>};
@group(0) @binding(9) var<storage,read> body_pixels:array<u32>;
fn branch_offset(b:Rigid,q:vec2<f32>)->f32 {
    if b.flex_right.w==0.0{return 0.0;}
    let dx=q.x-b.flex_left.w;let t=clamp((q.y/b.shape.y+0.5)*2.0,0.0,2.0);
    let i=min(u32(floor(t)),1u);let angles=select(b.flex_right,b.flex_left,dx<0.0);
    return mix(angles[i],angles[i+1u],t-f32(i))*dx*clamp(abs(dx)/8.0,0.0,1.0);
}
fn skin_node(b:Rigid,xy:vec2<u32>)->vec2<f32> {
    let i=u32(b.skeleton.x)+(xy.y*u32(b.skeleton.y)+xy.x)*2u;
    return vec2<f32>(bitcast<f32>(body_pixels[i]),bitcast<f32>(body_pixels[i+1u]));
}
fn skin_sample(b:Rigid,q:vec2<f32>)->mat3x2<f32> {
    let raw=(q+b.shape.xy*0.5)/b.skeleton.w;
    let uv=clamp(raw,vec2<f32>(0),b.skeleton.yz-1.0);
    let i=min(vec2<u32>(floor(uv)),vec2<u32>(b.skeleton.yz)-2u);let f=uv-vec2<f32>(i);
    let a=skin_node(b,i);let c=skin_node(b,i+vec2<u32>(0,1));
    let d=skin_node(b,i+vec2<u32>(1,1));let e=skin_node(b,i+vec2<u32>(1,0));
    let offset=mix(mix(a,e,f.x),mix(c,d,f.x),f.y);
    let dx=select(vec2<f32>(0),mix(e-a,d-c,f.y)/b.skeleton.w,raw.x>=0.0&&raw.x<=b.skeleton.y-1.0);
    let dy=select(vec2<f32>(0),mix(c-a,d-e,f.x)/b.skeleton.w,raw.y>=0.0&&raw.y<=b.skeleton.z-1.0);
    return mat3x2<f32>(offset,dx,dy);
}
fn skin_offset(b:Rigid,q:vec2<f32>)->vec2<f32>{return skin_sample(b,q)[0];}
fn rigid_local(b:Rigid,world:vec2<f32>)->vec2<f32>{
    let d=world-b.pose.xy;let q=vec2<f32>(d.x*b.pose.z+d.y*b.pose.w,-d.x*b.pose.w+d.y*b.pose.z);
    if b.skeleton.w>0.0 {
        // flex_right.x stores the actual skeletal excursion, without an 18px cap.
        if any(abs(q)>b.shape.xy*0.5+b.flex_right.x+2.0){return q;}
        var rest=q;
        for(var n=0;n<select(5,24,b.flex_right.y>0.5);n++){
            let s=skin_sample(b,rest);let error=rest+s[0]-q;
            if max(abs(error.x),abs(error.y))<0.0001{break;}
            let a=1.0+s[1].x;let c=s[1].y;let d=1.0+s[2].y;let e=s[2].x;
            let determinant=max(select(0.05,0.01,b.flex_right.y>0.5),a*d-e*c);
            rest-=vec2<f32>(d*error.x-e*error.y,a*error.y-c*error.x)/determinant;
        }
        return rest;
    }
    if b.flex_right.w==0.0{return q;}
    var rest=q;for(var n=0;n<6;n++){rest.y=q.y-branch_offset(b,rest);}return rest;
}
fn rigid_inside(b:Rigid,world:vec2<f32>)->bool {
    if b.details.w>0.5{return false;}
    var margin=2.0;
    if b.flex_right.w!=0.0{margin+=max(max(max(abs(b.flex_left.x),abs(b.flex_left.y)),abs(b.flex_left.z)),max(max(abs(b.flex_right.x),abs(b.flex_right.y)),abs(b.flex_right.z)))*b.shape.x*0.5;}
    if any(abs(world-b.pose.xy)>b.details.yz+vec2<f32>(margin)){return false;}
    let delta=world-b.pose.xy;
    var local=vec2<f32>(delta.x*b.pose.z+delta.y*b.pose.w,-delta.x*b.pose.w+delta.y*b.pose.z);
    // The fallen trunk uses its rigid rest raster; only its soft canopy is folded.
    if !(b.skeleton.w>0.0&&b.flex_right.y>0.5) {local=rigid_local(b,world);}
    if b.construction.x>0.0{return all(abs(local)<b.construction.xy*0.5);}
    if b.art.w>0.5{let pixel=rigid_raw_pixel(b,local+b.shape.xy*0.5);let mat=pixel&select(31u,255u,b.art.w>1.5);return mat!=0u&&mat!=14u&&(b.art.w>1.5||(pixel&128u)==0u);}
    if b.shape.z>0.5{return dot(local,local)<b.shape.x*b.shape.x*0.25;}
    return all(abs(local)<b.shape.xy*0.5);
}
fn rigid_visible(b:Rigid,world:vec2<f32>)->bool{if b.art.w>0.5{return rigid_material(b,rigid_local(b,world)+b.shape.xy*0.5)!=0u;}var visible=b;visible.details.w=0.0;return rigid_inside(visible,world);}
fn rigid_raw_pixel(b:Rigid,q:vec2<f32>)->u32 {
    let pixel=vec2<i32>(floor(q));
    if any(pixel<vec2<i32>(0))||pixel.x>=i32(b.art.y)||pixel.y>=i32(b.art.z){return 0u;}
    return body_pixels[u32(b.art.x)+u32(pixel.y)*u32(b.art.y)+u32(pixel.x)];
}
fn foliage_offset(b:Rigid,q:vec2<f32>)->vec2<f32> {
    if b.foliage_area.z<=0.0{return vec2<f32>(0);}
    let d=q-b.foliage_area.xy;
    let w=max(0.0,1.0-dot(d,d)/(b.foliage_area.z*b.foliage_area.z));
    return b.foliage_motion.xy*w*w;
}
fn foliage_texel(b:Rigid,q:vec2<f32>)->u32 {
    if b.art.w>1.5{return 0u;}
    let pixel=rigid_raw_pixel(b,q);let mat=pixel&31u;
    if mat==14u||mat==15u{return (pixel&0xffffff00u)|128u|14u;}
    let axis=(pixel>>5u)&3u;
    if mat!=8u||axis==0u{return 0u;}
    let direction=select(vec2<f32>(1,0),vec2<f32>(0,1),axis==2u);
    // The cached bridge requires foliage on both sides; read the closest donor.
    for(var d=1;d<=16;d++){
        let a=rigid_raw_pixel(b,q+direction*f32(d));
        if (a&31u)==14u||(a&31u)==15u{return (a&0xffffff00u)|128u|14u;}
        let c=rigid_raw_pixel(b,q-direction*f32(d));
        if (c&31u)==14u||(c&31u)==15u{return (c&0xffffff00u)|128u|14u;}
    }
    return 0u;
}
fn rigid_pixel(b:Rigid,q:vec2<f32>)->u32 {
    if b.art.w>1.5{return rigid_raw_pixel(b,q);}
    let base=rigid_raw_pixel(b,q);let mat=base&31u;
    if b.foliage_area.z<=0.0||(mat!=0u&&mat!=14u){return base;}
    let centre=q-b.shape.xy*0.5;
    if distance(centre,b.foliage_area.xy)>b.foliage_area.z+10.0{return base;}
    var rest=centre;
    for(var n=0;n<8;n++){rest=centre-foliage_offset(b,rest);}
    return foliage_texel(b,rest+b.shape.xy*0.5);
}
fn rigid_material(b:Rigid,q:vec2<f32>)->u32 {return rigid_pixel(b,q)&select(31u,255u,b.art.w>1.5);}
fn rigid_albedo(b:Rigid,q:vec2<f32>)->vec4<f32> {
    let value=rigid_pixel(b,q)>>8u;
    return vec4<f32>(vec3<f32>(f32(value>>16u),f32((value>>8u)&255u),f32(value&255u))/255.0,select(0.0,1.0,value!=0u));
}
