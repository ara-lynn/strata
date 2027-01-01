struct SurfaceParams {origin:vec4<i32>,settings:vec4<f32>,heights:array<vec4<f32>,128>};
@group(0) @binding(0) var materials:texture_2d<u32>;
@group(0) @binding(1) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(2) var previous:texture_2d<u32>;
@group(0) @binding(3) var output:texture_storage_2d<rg32uint,write>;
@group(0) @binding(4) var<uniform> p:SurfaceParams;
fn cells(q:vec2<i32>)->vec2<u32> {
    if any(q<vec2<i32>(0))||q.x>=16384||q.y>=5120{return vec2<u32>(0);}
    let c=q/128;let tag=tags[(c.y%8)*8+c.x%8];
    if tag.z!=1||any(tag.xy!=c){return vec2<u32>(0);}
    return textureLoad(materials,q%1024,0).rg;
}
fn mat(q:vec2<i32>)->u32 {return cells(q).r;}
fn rock(material:u32)->bool{let m=catalog_kind(material);return m==1u||m==2u||m==5u||m==6u||m==10u||m==12u||(m!=254u&&(material_catalog.entries[material].cluster.y!=0.0&&material_catalog.entries[material].cluster.y> -4.0));}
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

@group(0) @binding(5) var rear_height:texture_storage_2d<r32float,write>;
fn relief_noise(q:vec2<f32>)->f32 {
    let a=vec2<i32>(floor(q));let f=fract(q);let t=f*f*(3.0-2.0*f);
    var n:array<f32,4>;
    for(var i=0;i<4;i++) {
        let p=a+vec2<i32>(i%2,i/2);var h=u32(p.x)*374761393u^u32(p.y)*668265263u;
        h=(h^(h>>13u))*1274126177u;n[i]=f32((h^(h>>16u))&65535u)/32767.5-1.0;
    }
    return mix(mix(n[0],n[1],t.x),mix(n[2],n[3],t.x),t.y);
}
@compute @workgroup_size(8,8)
fn height_seed(@builtin(global_invocation_id) id:vec3<u32>) {
    if any(id.xy>=vec2<u32>(512)){return;}
    let q=vec2<i32>(id.xy);let world=q+p.origin.xy;let m=cells(world);
    var h= -1e20;
    if any(m!=vec2<u32>(0)) {
        let seed=textureLoad(previous,q,0).x;var d=CAVE_RELIEF.x;
        if seed!=0xffffffffu {
            let at=vec2<i32>(i32(seed&65535u),i32(seed>>16u));d=length(vec2<f32>(at-q));
        }
        if m.r!=0u {d=0.0;}
        h=CAVE_RELIEF.y*pow(1.0-smoothstep(0.0,CAVE_RELIEF.x,d),CAVE_SHOULDER_POWER)
            +CAVE_RELIEF.z*relief_noise(vec2<f32>(world)*CAVE_RELIEF.w);
    }
    textureStore(rear_height,q,vec4<f32>(h));
}

fn grain_edge_distance(world:vec2<i32>)->f32 {
 let q=clamp(world-p.origin.xy,vec2<i32>(0),vec2<i32>(511));let seed=textureLoad(previous,q,0).x;
 if seed==0xffffffffu{return 64.0;}
 return length(vec2<f32>(vec2<i32>(i32(seed&65535u),i32(seed>>16u))-q));
}
fn grain_surface(world:vec2<i32>,m:u32,profile:vec3<f32>)->vec4<f32> {
 let kind=u32(-profile.x);let cut=material_catalog.entries[m].cut;
 let seed=bitcast<u32>(p.origin.z)^u32(material_catalog.entries[m].pattern_shape.w)^(m*31u);
 let base=vec3<f32>(catalog_visual_at(m).rgb)/255.0;
 let matrix=max(base*select(0.9,0.74,kind==3u),vec3<f32>(1.0/255.0));
 let floor_height=select(0.80,0.72,kind==3u);
 var value=vec4<f32>(matrix,1.0+(floor_height-1.0)*profile.z);
 let chip=grain_sample(world,kind,cut.y,cut.z,i32(cut.w),material_catalog.entries[m].cluster.x,seed);
 if !chip.valid{return value;}
 var fade=1.0;
 if kind==3u {
  let center=chip.origin+chip.size/2;
  fade=1.0-smoothstep(6.0,profile.y,grain_edge_distance(center)+1.0);
  // Entire chip must belong to the same material: never clip a stone at the edge.
  if fade<=0.0{return value;}
  for(var y=0;y<chip.size.y;y++){for(var x=0;x<chip.size.x;x++){
   if grain_contains(vec2<i32>(x,y),chip.size,chip.seed)&&mat(chip.origin+vec2<i32>(x,y))!=m{return value;}
  }}
 }
 var color=base*(1.0+cut.x*(chip.variation*1.3-0.35));
 if kind==3u {color=mix(base,vec3<f32>(0.39,0.43,0.49),0.38)*(1.0+cut.x*(0.65+chip.variation));}
 if chip.shape.y< -0.45 {color*=1.08;}
 if chip.shape.y>0.45||chip.shape.x>0.65 {color*=0.78;}
 value=vec4<f32>(mix(matrix,color,fade),1.0+(mix(floor_height,chip.height,fade)-1.0)*profile.z);
 return vec4<f32>(clamp(value.rgb,vec3<f32>(1.0/255.0),vec3<f32>(1.0)),clamp(value.a,0.0,1.0));
}
@group(0) @binding(6) var stone_surface:texture_storage_2d<rgba8unorm,write>;
@compute @workgroup_size(8,8)
fn stone_skin(@builtin(global_invocation_id) id:vec3<u32>) {
 if any(id.xy>=vec2<u32>(512)){return;}
 let q=vec2<i32>(id.xy);let world=q+p.origin.xy;let m=mat(world);
 var value=vec4<f32>(0,0,0,select(1.0,0.0,m==0u));
 let profile=material_catalog.entries[m].cluster.yzw;
 if m!=0u&&catalog_kind(m)!=254u&&profile.x<0.0&&profile.x> -4.0 {
  let d=grain_edge_distance(world);
  if profile.x> -3.0||d<profile.y+2.0 {value=grain_surface(world,m,profile);}
 }
 if m!=0u&&catalog_kind(m)!=254u&&profile.x>0.0 {
  let seed=textureLoad(previous,q,0).x;var distance=64.0;
  if seed!=0xffffffffu {distance=length(vec2<f32>(vec2<i32>(i32(seed&65535u),i32(seed>>16u))-q));}
  if distance<profile.y+2.0 {
   let settings=material_catalog.entries[m].pattern_shape;
   let matrix=vec4<i32>(material_catalog.entries[m].pattern_transform);
   let pattern_seed=bitcast<u32>(p.origin.z)^u32(settings.w);
   let unit=256.0/sqrt(f32(matrix.x*matrix.w-matrix.y*matrix.z));
   let c=block_query(world,pattern_seed,matrix,false);
   let rounded=block_rounded_edge(c.edge,c.corner,settings.x*8.0*unit);
   let local_y=c.local.y/14.0;
   let edge=rounded/(unit*18.0*profile.z);
   var tone=select(3u,2u,(block_hash(world,pattern_seed^c.hash)&1023u)>880u);
   if edge<0.14&&local_y> -0.05 {tone=2u;}
   if edge<0.09&&local_y>0.05 {tone=1u;}
   if edge>=0.04&&edge<0.095&&local_y< -0.12 {tone=4u;}
   if edge<0.045 {tone=0u;}
   let base=vec3<u32>(catalog_visual_at(m).rgb);
   let shaded=clamp(base*STONE_TONES[tone]/256u,vec3<u32>(1u),vec3<u32>(255u));
   let contrast=u32(settings.y);
   let rgb=vec3<f32>(clamp((shaded*contrast+base*(256u-contrast)+vec3<u32>(128u))/256u,vec3<u32>(1u),vec3<u32>(255u)))/255.0;
   let fade=1.0-smoothstep(profile.y*0.6,profile.y,distance);
   let local=c.local;
   let slope=vec2<f32>(f32((c.hash>>10u)&7u)-3.0,f32((c.hash>>16u)&7u)-3.0);
   let face=clamp(0.94-dot(local,local)*0.0008+dot(local,slope)*0.003,0.65,1.0);
   let bevel=smoothstep(0.2*profile.z*unit,2.2*profile.z*unit,rounded)*face;
   value=vec4<f32>(rgb,clamp(1.0+(bevel-1.0)*settings.z*fade,0.0,1.0));
  }
 }
 textureStore(stone_surface,q,value);
}
