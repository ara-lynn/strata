struct Params {
    camera: vec4<f32>, // xy world camera, zw physical surface size
    player: vec4<f32>, // xy top centre, z night, w seconds
    aim: vec4<f32>,
    hud:vec4<f32>,
    motion:vec4<f32>,
    actor:vec4<f32>,
    grab:vec4<f32>,
    fog_forest:vec4<f32>,
    fog_caves:vec4<f32>,
    fog_front:vec4<f32>,
    fx:vec4<f32>,
    enemy_info:vec4<f32>,
    enemies:array<Grain,128>,
    far_tags:array<vec4<i32>,64>,
    enemy_velocity:array<vec4<f32>,128>,
};
@group(0) @binding(12) var<storage,read> actor_atlas:array<u32>;
struct PointLight {position:vec4<f32>,color:vec4<f32>,glow:vec4<f32>};
struct Lighting {info:vec4<f32>,sources:array<PointLight,16>};
@group(0) @binding(13) var<uniform> lighting:Lighting;
struct SkyParams {origin:vec4<i32>,sun:vec4<f32>};
@group(0) @binding(14) var skylight:texture_2d<f32>;
@group(0) @binding(15) var<uniform> sky:SkyParams;
fn sky_visibility(world:vec2<f32>)->vec2<f32>{
    let d=world-vec2<f32>(sky.origin.xy);let q=vec2<i32>(floor(vec2<f32>(d.x-floor(d.y*sky.sun.y),d.y)));
    if any(q<vec2<i32>(0))||any(q>=vec2<i32>(512)){return vec2<f32>(0);}
    return textureLoad(skylight,q,0).xy;
}
fn sky_at(world:vec2<f32>)->vec2<f32>{return sky_visibility(world)*sky.sun.x;}
fn display_to_linear(color:vec3<f32>)->vec3<f32>{
    let c=clamp(color,vec3<f32>(0),vec3<f32>(1));
    return select(pow((c+0.055)/1.055,vec3<f32>(2.4)),c/12.92,c<=vec3<f32>(0.04045));
}
fn opacity(m:u32)->f32{if catalog_known(m){return catalog_shadow_at(m);}return 1.0;}
struct House {position:vec4<f32>,state:vec4<f32>};
@group(0) @binding(7) var buildings:texture_2d_array<u32>;
@group(0) @binding(8) var<uniform> houses:array<House,8>;
fn construction_color(m:u32,source:vec2<i32>,back:bool)->vec3<f32>{let row=source.y/7;let mortar=source.y%7==0||(source.x+(row%2)*6)%13==0;let joint=source.y%5==0||source.x%23==0;var base=select(vec3<f32>(128,137,132),vec3<f32>(157,109,65),m==8u)/255.0;let line=select(mortar,joint,m==8u);base*=select(0.94,0.7,line);return base*select(1.0,0.67,back);}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var terrain: texture_2d<u32>;
struct Grain { data:vec4<f32>,motion:vec4<f32> };
@group(0) @binding(2) var<storage,read> grains:array<Grain>;
@group(0) @binding(3) var<storage,read> water:array<u32>;
@group(0) @binding(4) var<storage,read> water_tags:array<vec4<i32>>;
@group(0) @binding(5) var<storage,read> rigids:array<Rigid>;
@group(0) @binding(6) var<storage,read> dynamic_mask:array<u32>;
struct GasParams {origins:vec4<i32>,time:vec4<f32>,wind:vec4<f32>};
@group(0) @binding(10) var<storage,read> gas_field:array<vec4<f32>>;
@group(0) @binding(11) var<uniform> gas_p:GasParams;
fn gas_at(pos:vec2<i32>)->vec4<f32>{let local=pos-gas_p.origins.zw;if any(local<vec2<i32>(0))||any(local>=vec2<i32>(512)){return vec4<f32>(0);}var v=gas_field[u32(local.y*512+local.x)];if gas_p.wind.y>0.0 {v.z=unpack2x16float(bitcast<u32>(v.z)&65535u).x;}return v;}
fn gas_kind(pos:vec2<i32>)->u32 {let local=pos-gas_p.origins.zw;if gas_p.wind.y<=0.0||any(local<vec2<i32>(0))||any(local>=vec2<i32>(512)){return 0u;}return (bitcast<u32>(gas_field[u32(local.y*512+local.x)].z)>>16u)&255u;}
fn dynamic_cell(pos:vec2<i32>)->bool {
    if any(pos<vec2<i32>(0))||pos.x>=16384||pos.y>=5120{return false;}
    let chunk=pos/128;let slot=(chunk.y%8)*8+chunk.x%8;
    let tag=water_tags[slot];if tag.z!=1||any(tag.xy!=chunk){return false;}
    let local=pos%128;return dynamic_mask[u32(slot*16384+local.y*128+local.x)]!=0u;
}
fn liquid(pos:vec2<i32>)->f32 {
    if any(pos<vec2<i32>(0))||pos.x>=16384||pos.y>=5120{return 0.0;}
    let chunk=pos/128;let slot=(chunk.y%8)*8+chunk.x%8;
    let tag=water_tags[slot];if tag.z!=1||any(tag.xy!=chunk){return 0.0;}
    let local=pos%128;return f32(water[u32(slot*16384+local.y*128+local.x)])/4096.0;
}
fn water_density_base(pos:vec2<i32>)->f32 {
    if cell(pos).r!=0u{return 0.0;}
    var density=0.0;
    // Compact binomial reconstruction removes the pair solver's Nyquist mode.
    // Gate diagonal taps by both faces so water cannot bridge a solid corner.
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let q=pos+vec2<i32>(x,y);if cell(q).r!=0u{continue;}
        if x!=0&&y!=0&&(cell(pos+vec2<i32>(x,0)).r!=0u||cell(pos+vec2<i32>(0,y)).r!=0u){continue;}
        let weight=select(1.0,2.0,x==0)*select(1.0,2.0,y==0)/16.0;
        density+=min(1.0,liquid(q))*weight;
    }}return density;
}
// Wave displacement belongs to the free surface, not to a screen-space ring.
fn surface_wave_height(pos:vec2<i32>)->f32 {
    // Most fragments are dry air, deep liquid or solid: avoid searching there.
    if cell(pos).r!=0u{return 0.0;}
    let wet=liquid(pos);
    if wet<0.01 {
        var nearby=false;for(var d=1;d<=12;d++){if liquid(pos+vec2<i32>(0,d))>=0.01{nearby=true;break;}}
        if !nearby{return 0.0;}
    }
    if wet>0.99&&liquid(pos-vec2<i32>(0,12))>0.99{return 0.0;}
    var up=true;var down=true;
    for(var offset=0;offset<=24;offset++) {
        let dy=select(-(offset+1)/2,offset/2,offset%2==0);
        if (dy<0&&!up)||(dy>0&&!down){continue;}
        let q=pos+vec2<i32>(0,dy);
        if cell(q).r!=0u {if dy<0{up=false;}else{down=false;}continue;}
        if any(q<vec2<i32>(0))||q.x>=16384||q.y>=5120{continue;}
        let c=q/128;let slot=(c.y%8)*8+c.x%8;
        let tag=water_tags[slot];if tag.z!=1||any(tag.xy!=c){continue;}
        let local=q%128;let i=u32(slot*16384+local.y*128+local.x);
        let h=bitcast<f32>(water[3145728u+i]);
        if abs(h)>0.00001{return h;}
    }
    return 0.0;
}
fn water_density(pos:vec2<i32>)->f32 {
    if cell(pos).r!=0u{return 0.0;}
    var h=surface_wave_height(pos);
    if abs(h)<0.001{return water_density_base(pos);}
    // Pin the wetted bottom and taper only the free-surface reconstruction.
    // Shifting an entire shallow column sampled solid ground and opened holes.
    for(var depth=1;depth<=12;depth++) {
        if cell(pos+vec2<i32>(0,depth)).r!=0u {let bed=f32(depth-1);h=clamp(h,-bed,bed)*smoothstep(0.0,11.0,bed);break;}
    }
    if abs(h)<0.001{return water_density_base(pos);}
    let y=f32(pos.y)-h;let q=vec2<i32>(pos.x,i32(floor(y)));
    return mix(water_density_base(q),water_density_base(q+vec2<i32>(0,1)),fract(y));
}
struct VertexOut { @builtin(position) pos:vec4<f32>, @location(0) uv:vec2<f32> };
@vertex fn vertex(@builtin(vertex_index) i:u32)->VertexOut {
    let uv=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));
    return VertexOut(vec4<f32>(uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),0.0,1.0),uv);
}
// The GPU phase carrier is authoritative before asynchronous CPU collision feedback.
fn phase_material(material:u32,index:u32)->u32 {
    if p.enemy_info.y<0.5{return material;}
    let state=water[6291456u+index];
    if (state&65535u)>0u{return u32(p.enemy_info.z);}
    if (state&131072u)!=0u&&material==u32(p.enemy_info.z){return 0u;}
    return material;
}
fn terrain_material(pos:vec2<i32>)->u32 {
    if pos.x<0||pos.y<0||pos.x>=16384||pos.y>=5120 {return 0u;}
    let chunk=pos/128;let slot=(chunk.y%8)*8+chunk.x%8;let tag=water_tags[slot];
    if tag.z!=1||any(tag.xy!=chunk){return 0u;}
    let local=pos%128;let index=u32(slot*16384+local.y*128+local.x);
    return phase_material(textureLoad(terrain,pos%vec2<i32>(1024),0).r,index);
}
fn cell(pos:vec2<i32>)->vec4<u32> {
    if pos.x<0||pos.y<0||pos.x>=16384||pos.y>=5120 {return vec4<u32>(0u);}
    let chunk=pos/128;let slot=(chunk.y%8)*8+chunk.x%8;let tag=water_tags[slot];
    if tag.z!=1||any(tag.xy!=chunk){return vec4<u32>(0u);}
    var data=textureLoad(terrain,pos%vec2<i32>(1024),0);
    let local=pos%128;let index=u32(slot*16384+local.y*128+local.x);
    let phase=phase_material(data.r,index);
    if phase!=data.r {data.r=phase;data.b=0u;data.a=phase;}
    if dynamic_mask[index]!=0u&&data.r==0u {data.r=8u;}
    return data;
}
fn palette(m:u32)->vec3<f32> {
    if catalog_known(m){return catalog_visual_at(m).xyz/255.0;}
    return vec3<f32>(133,106,68)/255.0;
}
// A shared snow material for terrain, attached grains and airborne powder.
fn snow_color(world:vec2<f32>,illumination:vec3<f32>)->vec3<f32> {
    let ip=vec2<i32>(floor(world));let grain=hash(ip);
    var color=palette(21u)*(0.96+grain*0.04)*illumination;
    if grain<0.88 {return color;}
    let crystal=normalize(vec3<f32>((hash(ip+vec2<i32>(31,7))-0.5)*1.4,(hash(ip+vec2<i32>(5,41))-0.5)*1.4,1));
    let eye=normalize(vec3<f32>((p.camera.xy+vec2<f32>(200,150)-world)*0.005,1));
    let sky_light=sky_at(world);let daylight=max(sky_light.x,sky_light.y)*mix(1.0,0.18,p.player.z);
    let sun_axis=normalize(vec3<f32>(-0.5,-0.65,0.9));
    var glint=vec3<f32>(0.82,0.94,1.0)*pow(max(0.0,dot(crystal,normalize(sun_axis+eye))),42.0)*daylight*2.6;
    for(var n=0u;n<u32(lighting.info.x);n++) {
        let l=lighting.sources[n];let delta=l.position.xy-world;let distance=length(delta);
        if distance>=l.position.z {continue;}
        let spec=pow(max(0.0,dot(crystal,normalize(normalize(vec3<f32>(delta,24))+eye))),42.0);
        if spec<0.02 {continue;}
        var shadow=0.0;
        for(var k=1;k<9;k++){shadow+=optical_density(vec2<i32>(world+delta*f32(k)/9.0))*distance/9.0;}
        let strength=pow(1.0-distance/l.position.z,2.0)*l.position.w*exp(-shadow);
        glint+=l.color.rgb*strength*spec*2.6;
    }
    return color+glint;
}
fn hash(pos:vec2<i32>)->f32 {
    var h=u32(pos.x)*374761393u^u32(pos.y)*668265263u^137u;
    h=(h^(h>>13u))*1274126177u;return f32(h^(h>>16u))/4294967295.0;
}
struct SurfaceParams {origin:vec4<i32>,settings:vec4<f32>,regions:array<vec4<u32>,128>};
@group(0) @binding(21) var stone_surface:texture_2d<f32>;
@group(0) @binding(22) var stone_normals:texture_2d<f32>;
@group(0) @binding(20) var rear_height:texture_2d<f32>;
@group(0) @binding(16) var surface_field:texture_2d<u32>;
@group(0) @binding(17) var<uniform> surface:SurfaceParams;
// Two-dimensional diffuse sky visibility, independent of the height of a
// foreground column or the silhouette of the editable background wall.
fn cave_depth(world:vec2<f32>)->f32 {
    let m=cell(vec2<i32>(floor(world))).r;
    // Opaque cuts keep a broad biome ambient. Sampling their own shadow, or
    // switching probes at nearest-face boundaries, produces black/faceted cuts.
    // Direct skylight and point-light occlusion remain geometry-dependent.
    if m==1u||m==2u||m==5u||m==6u||m==10u||m==12u {return atmosphere_depth(world);}
    return 1.0-smoothstep(0.02,0.65,sky_visibility(world).y);
}
// A cached coarse environment field, independent of direct shadow projection.
fn region_value(q:vec2<i32>)->f32 {
    let c=clamp(q,vec2<i32>(0),vec2<i32>(39));let index=u32(c.y*40+c.x);
    let word=surface.regions[index/16u][(index/4u)%4u];
    return f32((word>>((index%4u)*8u))&255u)/255.0;
}
fn atmosphere_depth(world:vec2<f32>)->f32 {
    let q=(world-surface.settings.zw)/16.0-vec2<f32>(0.5);
    if surface.origin.w==0||any(q<vec2<f32>(0))||any(q>vec2<f32>(39)) {
        return smoothstep(-32.0,192.0,world.y-surface.settings.y);
    }
    let i=vec2<i32>(floor(q));let f=fract(q);let t=f*f*(vec2<f32>(3)-2.0*f);
    return mix(mix(region_value(i),region_value(i+vec2<i32>(1,0)),t.x),
        mix(region_value(i+vec2<i32>(0,1)),region_value(i+vec2<i32>(1,1)),t.x),t.y);
}
struct RockFace {distance:f32,normal:vec2<f32>,backing:f32,source:vec2<i32>,material:u32};
fn rock_face(ip:vec2<i32>)->RockFace {
    let q=ip-surface.origin.xy;
    if any(q<vec2<i32>(0))||any(q>=vec2<i32>(512)){return RockFace(64.0,vec2<f32>(0,-1),1.0,ip,0u);}
    let packed=textureLoad(surface_field,q,0).xy;
    if packed.x==0xffffffffu{return RockFace(64.0,vec2<f32>(0,-1),1.0,ip,0u);}
    let source=surface.origin.xy+vec2<i32>(i32(packed.x&65535u),i32(packed.x>>16u));
    let delta=vec2<f32>(source-ip);let distance=length(delta);
    var normal=vec2<f32>(f32((packed.y>>16u)&255u),f32(packed.y>>24u))/127.5-1.0;
    if distance>0.1 {normal=delta/distance;if cell(ip).r==0u {normal= -normal;}}
    return RockFace(distance,normal,f32((packed.y>>8u)&255u)/255.0,source,packed.y&255u);
}
// World-aligned scalar height; never differentiate quantized albedo/noise.
fn rear_sample(q:vec2<i32>,fallback:f32)->f32 {
    let v=textureLoad(rear_height,clamp(q,vec2<i32>(0),vec2<i32>(511)),0).r;
    return select(v,fallback,v< -1e10);
}
fn rear_normal_at(ip:vec2<i32>)->vec3<f32> {
    let q=ip-surface.origin.xy;
    if any(q<vec2<i32>(1))||any(q>=vec2<i32>(511)){return vec3<f32>(0,0,1);}
    let h=rear_sample(q,0.0);
    let dx=(rear_sample(q+vec2<i32>(1,0),h)-rear_sample(q-vec2<i32>(1,0),h))*0.5;
    let dy=(rear_sample(q+vec2<i32>(0,1),h)-rear_sample(q-vec2<i32>(0,1),h))*0.5;
    return normalize(vec3<f32>(-dx,-dy,1.0));
}
// Optical coefficients from lighting.js, integrated in world-pixel distance.
// Using a minimum attenuation per sample made nearby light stop after one pixel.
fn material_absorption(m:u32)->f32 {
    if catalog_known(m){return catalog_visual_at(m).w;}
    return 0.18;
}
fn optical_density(ip:vec2<i32>)->f32 {
    let m=cell(ip).r;var density=material_absorption(m)*opacity(m);
    if density==0.0{return 0.0;}
    if m==1u||m==2u||m==6u||m==10u||m==12u {
        let q=ip-surface.origin.xy;
        if all(q>=vec2<i32>(0))&&all(q<vec2<i32>(512)) {
            let data=textureLoad(surface_field,q,0).xy;
            if data.x!=0xffffffffu {density*=mix(1.0,0.38,f32((data.y>>8u)&255u)/255.0);}
        }
    } else if dynamic_cell(ip) {
        var neighbours=0;
        for(var i=0;i<4;i++) {
            let direction=array<vec2<i32>,4>(vec2<i32>(2,0),vec2<i32>(-2,0),vec2<i32>(0,2),vec2<i32>(0,-2));
            if cell(ip+direction[i]).r!=0u {neighbours++;}
        }
        if neighbours<2 {density*=0.18;}
    }
    return density;
}
fn light_color(color:vec3<f32>,cave:f32)->vec3<f32> {
    let peak=max(0.001,max(color.r,max(color.g,color.b)));
    return mix(color,pow(color/peak,vec3<f32>(1.45))*peak,cave)*mix(1.0,1.55,cave);
}
fn relief_light(world:vec2<f32>,normal:vec3<f32>,back:bool,contour:f32,shoulder:f32)->vec3<f32> {
    // Paused editing displays albedo; testing and gameplay use physical lighting.
    if p.actor.z< -1.5 {return vec3<f32>(1.0);}
    let source=p.player.xy+vec2<f32>(0,8);let delta=world-source;let distance=length(delta);
    let aim=normalize(p.aim.xy-source+vec2<f32>(0.001));
    let cone=smoothstep(0.78,0.96,dot(normalize(delta+vec2<f32>(0.001)),aim));
    var strength=exp(-distance/72.0)*0.95+cone*exp(-distance/145.0)*1.5;
    let cave=cave_depth(world);let player_depth=smoothstep(0.0,1.0,p.motion.w);
    // Above ground the player's cave light has exactly zero contribution.
    // Diagnostic flag (motion.z >= 2) retains the original 24-sample path.
    if player_depth>0.0||p.motion.z>=2.0 {
        var blocked=0.0;
        for(var i=1;i<25;i++){let probe=vec2<i32>(source+delta*f32(i)/25.0);blocked+=optical_density(probe)*distance/25.0;}
        strength*=exp(-blocked)*player_depth;
    }else{strength=0.0;}
    let rock_ambient=select(mix(0.065,0.19,player_depth),0.045,back);
    let ambient=mix(mix(0.8,0.18,p.player.z),rock_ambient,cave);
    var result=vec3<f32>(ambient);
    let daylight=sky_at(world);let skylit=(daylight.x*0.75+daylight.y*0.4)*cave;
    let sun_color=mix(vec3<f32>(1,0.89,0.65),vec3<f32>(0.5,0.68,1),p.player.z);
    result+=sun_color*skylit*select(1.0,0.45,back);
    let player_axis=normalize(vec3<f32>(-delta,20));
    let player_facing=max(0.0,dot(normal,player_axis));
    let player_spec=pow(max(0.0,dot(normal,normalize(player_axis+vec3<f32>(0,0,1)))),9.0);
    result+=vec3<f32>(1,0.86,0.64)*strength*select(1.0,0.45,back)
        *(0.78+0.28*player_facing+contour*player_facing*1.3
        +shoulder*(0.28*player_facing+0.85*player_spec)*min(1.0,strength)*smoothstep(0.15,0.65,strength));
    var firelight=max(0.0,gas_at(vec2<i32>(world)).y)*1.8;
    for(var n=0;n<8;n++){let angle=f32(n)*0.785398;firelight+=max(0.0,gas_at(vec2<i32>(world)+vec2<i32>(vec2<f32>(cos(angle),sin(angle))*14.0)).y)*0.26;}
    result+=vec3<f32>(1,0.32,0.055)*firelight;
    for(var n=0u;n<u32(lighting.info.x);n++) {
        let l=lighting.sources[n];let diff=world-l.position.xy;let d=length(diff);
        if d>=l.position.z||liquid(vec2<i32>(l.position.xy))>0.15&&(l.color.w<1.5||l.color.w>4.5){continue;}
        var shadow=0.0;
        for(var k=1;k<19;k++){let probe=vec2<i32>(l.position.xy+diff*f32(k)/19.0);var density=optical_density(probe);
            if l.glow.z>0.0&&terrain_material(probe)==0u&&rigid_inside(rigids[u32(l.glow.z)-1u],vec2<f32>(probe)+vec2<f32>(0.5)){density=0.0;}
            shadow+=density*d/19.0;}
        let fade=pow(1.0-d/l.position.z,2.0)*l.position.w;
        let visibility=exp(-shadow);
        let axis=normalize(vec3<f32>(-diff,20.0));
        let facing=max(0.0,dot(normal,axis));
        let spec=pow(max(0.0,dot(normal,normalize(axis+vec3<f32>(0,0,1)))),mix(18.0,9.0,shoulder));
        let color=light_color(l.color.rgb,cave);
        result+=color*visibility*select(1.0,0.55,back)*(
            fade*(0.7+0.4*facing+contour*facing*1.8)
            +fade*fade*(0.15+shoulder*0.85)*spec
                *mix(1.0,smoothstep(0.1,0.65,fade),shoulder));
    }
    return result;
}
fn surface_light(world:vec2<f32>,normal:vec3<f32>,back:bool)->vec3<f32>{return relief_light(world,normal,back,0.0,0.0);}
fn lamp(world:vec2<f32>,back:bool)->vec3<f32>{return surface_light(world,vec3<f32>(0,0,1),back);}
// Apply atmosphere to scenery only. Debris switches to the actor plane and
// immediately regains its intrinsic color; no tint is baked into its texture.
fn scenery_fog(color:vec3<f32>,world:vec2<f32>,layer:f32,illumination:vec3<f32>)->vec3<f32>{
    if abs(layer)<0.5{return color;}
    let underground=atmosphere_depth(world);
    let profile=mix(p.fog_forest,p.fog_caves,underground);
    let front=layer>0.5;
    let density=select(profile.w,mix(p.fog_front.x,p.fog_front.y,underground),front);
    let daylight=mix(mix(1.0,0.24,p.player.z),0.34,underground);
    let scattered=max(vec3<f32>(daylight),min(illumination,vec3<f32>(1.4))*0.6);
    let tint=profile.rgb*scattered*select(1.0,0.28,front);
    if front {return mix(color,tint,density);}
    // Preserve the material's light/dark structure: tint it first, then add only
    // a small amount of aerial scattering. A pale wash must not flatten bark.
    let peak=max(0.001,max(profile.r,max(profile.g,profile.b)));
    let hue=profile.rgb/peak;
    let toned=color*mix(vec3<f32>(1.0),hue,density*0.7);
    return mix(toned,tint,density*0.18);
}
fn body_color(b:Rigid,world:vec2<f32>,ip:vec2<i32>)->vec3<f32>{
        let local=rigid_local(b,world+vec2<f32>(0.5));let q=local+b.shape.xy*0.5;
        let noise=hash(vec2<i32>(floor(q)));
        var base=vec3<f32>(0.54,0.37,0.19);
        var body_normal=normalize(vec3<f32>(local/b.shape.xy,0.65));
        if b.art.w>0.5 {
            let mat=rigid_material(b,q);let source=vec2<i32>(b.texture_origin.xy+floor(q));
            base=palette(mat)*(0.78+hash(source)*0.16+hash(source/vec2<i32>(9,3))*0.14);
            if mat==1u||mat==2u||mat==6u {base=rock_albedo(mat,vec2<f32>(source));}
            var edge=0.0;var edge_normal=vec2<f32>(0);
            for(var d=1;d<=6;d++){
                let dd=f32(d);let right=rigid_material(b,q+vec2<f32>(dd,0))==0u;
                let left=rigid_material(b,q-vec2<f32>(dd,0))==0u;
                let down=rigid_material(b,q+vec2<f32>(0,dd))==0u;
                let up=rigid_material(b,q-vec2<f32>(0,dd))==0u;
                if right||left||down||up {edge=max(edge,1.0-dd/7.0);}
                edge_normal+=vec2<f32>(f32(right)-f32(left),f32(down)-f32(up))/dd;
            }
            if mat==1u||mat==2u||mat==6u {
                let detail=rock_normal(mat,vec2<f32>(source));
                let normal=normalize(mix(detail,normalize(vec3<f32>(edge_normal,0.85)),edge*0.8));
                body_normal=vec3<f32>(normal.x*b.pose.z-normal.y*b.pose.w,normal.x*b.pose.w+normal.y*b.pose.z,normal.z);
            }
            base*=0.58+edge*0.8;
            if mat==8u{base=palette(8u)*(0.72+hash(source)*0.16+hash(source/vec2<i32>(2,9))*0.18);}
            if mat==14u||mat==15u{let top=select(0.74,1.34,rigid_material(b,q-vec2<f32>(0,4))==0u);base=palette(14u)*(top+hash(source)*0.2+hash(source/3)*0.16);}
            let detailed=rigid_albedo(b,q);if detailed.a>0.5{base=detailed.rgb;}
        }else if b.shape.w==1.0 {
            base=rock_albedo(2u,vec2<f32>(b.texture_origin.xy+floor(q)));
        }else{
            base*=0.8+noise*0.13+hash(vec2<i32>(floor(q/vec2<f32>(2,7))))*0.2;
            if min(q.x,b.shape.x-q.x)<1.0||min(q.y,b.shape.y-q.y)<1.0 {base*=0.63;}
            if b.shape.w==0.0&&(abs(local.x-local.y)<1.0||abs(local.x+local.y)<1.0){base*=1.3;}
        }
        if b.art.w<0.5&&b.foliage_area.w<0.0 {
            let delta=local-b.foliage_area.xy;
            let uneven=sin(local.x*0.71+sin(local.y*0.53))*0.65+sin(local.y*0.83-local.x*0.31)*0.4;
            let burn=1.0-smoothstep(b.foliage_area.z-1.6,b.foliage_area.z+1.4,length(delta)+uneven);base*=1.0-burn*0.65;
        }
        let illumination=max(vec3<f32>(0.06),surface_light(world,body_normal,false));
        var result=base*illumination;
        if liquid(ip+vec2<i32>(-i32(b.details.y)-2,0))>0.1||liquid(ip+vec2<i32>(i32(b.details.y)+2,0))>0.1 {result=mix(result,result*vec3<f32>(0.6,0.85,1.1),0.3);}
        if b.construction.z>0.5{result=construction_color(select(2u,8u,b.construction.z>1.5),vec2<i32>(b.texture_origin.xy+floor(q)),false)*max(vec3<f32>(0.15),lamp(world,false));}
        return scenery_fog(result,world,b.texture_origin.w,illumination);
}
@group(0) @binding(18) var far_atlas:texture_2d<u32>;
fn far_objects(screen:vec2<f32>,color:vec3<f32>,depth:f32)->vec3<f32>{
    let q=vec2<i32>(screen+floor(p.camera.xy*0.78));
    if any(q<vec2<i32>(0)){return color;}
    let chunk=q/128;let slot=(chunk.y%8)*8+chunk.x%8;
    let tag=p.far_tags[u32(slot)];if tag.z!=1||any(tag.xy!=chunk){return color;}
    let pixel=textureLoad(far_atlas,q%1024,0);
    if pixel.a==0u{return color;}
    let albedo=vec3<f32>(pixel.rgb)/255.0;
    if p.actor.z< -2.5 {return albedo;}
    let luminance=dot(albedo,vec3<f32>(0.25,0.60,0.15));
    let profile=mix(p.fog_forest,p.fog_caves,depth);
    let fog=profile.rgb;
    // Underground distant scenery remains below the night-time surface ambient.
    let ambient=mix(mix(0.9,0.23,p.player.z),0.14,depth);
    // Preserve broad material values while suppressing small albedo contrasts.
    let peak=max(0.001,max(fog.r,max(fog.g,fog.b)));
    // Far scenery has narrow material value ranges, unlike the nearer rear
    // plane. Keep the fog hue rather than washing the object towards white.
    let softened=vec3<f32>(0.36)+(albedo-vec3<f32>(0.36))*0.3;
    let toned=softened*fog/peak;
    let haze=mix(0.72,0.8+profile.w*0.1,depth);
    let tinted=mix(toned,fog*(0.44+luminance*0.24),haze)*ambient;
    return tinted;
}
struct ScenePixel { @location(0) color:vec4<f32>, @location(1) emission:vec4<f32> };
fn scene_pixel(color:vec3<f32>,emission:vec3<f32>,radius:f32,blocked:bool)->ScenePixel {
 let a=select(select(0.0,-1.0,blocked),radius,any(emission>vec3<f32>(0)));
 return ScenePixel(vec4<f32>(display_to_linear(color),1),vec4<f32>(emission,a));
}
fn backdrop(world:vec2<f32>,screen:vec2<f32>)->vec3<f32> {
    let ip=vec2<i32>(world);let data=cell(ip);let depth=cave_depth(world);
    // Erased foreground/backing exposes the same parallax plane; only its
    // atmosphere changes with depth, independently of the editable cut lighting.
    let far_depth=atmosphere_depth(world);
    var color=mix(sky_color(screen),p.fog_caves.rgb*0.09,far_depth);
    color=far_objects(screen,color,far_depth);
    if data.g!=0u {
        let material=select(data.g,2u,data.g==3u||data.g==4u);
        let fixed=rock_albedo(material,world)*0.52;
        if p.actor.z< -1.5 {
            color=fixed;
        } else if p.fx.w== -1.0||p.fx.w== -3.0 {
            // Diagnostic reference: former nearest-seed backing and noisy normals.
            let face=rock_face(ip);
            let distant_point=floor(world-p.camera.xy*vec2<f32>(0.1,0.05));
            let distant=rock_albedo(material,distant_point)*0.28;
            let recess=(1.0-face.backing)*(1.0-smoothstep(16.0,27.0,face.distance));
            let rear=mix(fixed,distant,recess);
            let band=max(0.0,1.0-abs(face.distance-5.5)/2.5)*face.backing*select(1.0,0.0,liquid(ip)>0.015);
            let normal=normalize(mix(rock_normal(material,world),normalize(vec3<f32>(face.normal*0.78,0.63)),band));
            color=rear*relief_light(world,normal,true,0.0,band*depth);
        } else {
            let normal=rear_normal_at(ip);
            let shoulder=smoothstep(0.04,0.55,length(normal.xy))*select(1.0,0.0,liquid(ip)>0.015);
            color=fixed*relief_light(world,normal,true,0.0,shoulder*depth);
        }
    }
    for(var n=0u;n<u32(p.aim.w);n++){
        let h=houses[n];let q=ip-vec2<i32>(h.position.xy);
        if all(q>=vec2<i32>(0))&&all(q<vec2<i32>(h.position.zw)){
            let wall=textureLoad(buildings,q,i32(n),0).g;
            if wall!=0u{color=construction_color(wall,ip,true)*lamp(world,true);}
        }
    }
    return color;
}
fn water_refraction(world:vec2<f32>,amount:f32)->vec2<f32> {
    if p.fx.z>0.5||amount<0.05||cell(vec2<i32>(world)).r!=0u{return vec2<f32>(0);}
    let ip=vec2<i32>(world);var flow=vec2<f32>(0);
    if liquid(ip)>0.0 {
        let c=ip/128;let slot=(c.y%8)*8+c.x%8;let q=ip%128;
        let i=u32(slot*16384+q.y*128+q.x);
        flow=vec2<f32>(bitcast<f32>(water[1048576u+i]),bitcast<f32>(water[2097152u+i]));
    }
    let t=p.player.w;
    let drift=vec2<f32>(sin(world.y*0.14+t*1.2)+sin(world.x*0.07-world.y*0.04-t*0.8)*0.5,
        cos(world.x*0.13+t*1.05)*0.5);
    let slope=surface_wave_height(ip+vec2<i32>(2,0))-surface_wave_height(ip-vec2<i32>(2,0));
    let stir=clamp(length(flow)*0.015,0.0,1.8);
    let warp=drift*(0.95+stir)+vec2<f32>(slope*0.65,flow.y*0.006);
    return round(clamp(warp*smoothstep(0.05,0.6,amount),vec2<f32>(-4),vec2<f32>(4)));
}
// Most inclusions are small chips; larger pebbles are occasional accents.
fn cut_stone_size(seed:u32)->i32 {
    let bucket=seed%10u;
    if bucket<7u {return 2+i32((seed>>4u)&1u);}
    if bucket<9u {return 3+i32((seed>>4u)&1u);}
    return 5+i32((seed>>4u)%3u);
}
// The same irregular pixel silhouette is used for drawing and whole-stone fitting.
fn cut_stone_contains(pixel:vec2<i32>,size:vec2<i32>,seed:u32)->bool {
    if any(pixel<vec2<i32>(0))||any(pixel>=size) {return false;}
    let p=(vec2<f32>(pixel)+vec2<f32>(0.5))/vec2<f32>(size)*2.0-1.0;
    let flip=select(-1.0,1.0,(seed&1u)!=0u);
    let skew=(f32((seed>>3u)&3u)-1.5)*0.13;
    let v=vec2<f32>(p.x*flip+skew*p.y,p.y);
    let a=abs(v);
    switch (seed>>6u)%6u {
        case 0u: {return dot(v,v)<=1.0;}
        case 1u: {return max(a.x,a.y)<0.98&&a.x+a.y<1.48&&v.x*0.6+v.y<1.05;}
        case 2u: {return a.x*0.8+a.y<1.12&&dot(v,v)<1.22;}
        case 3u: {return v.x> -0.94&&v.x<0.78-0.28*v.y&&a.x+a.y<1.5;}
        case 4u: {return abs(v.x+0.3*v.y)+0.75*a.y<1.1&&dot(v,v)<1.25;}
        default: {return dot(v,v)<1.08&&v.x-v.y*0.5<0.79;}
    }
}
// One jittered, bounded inclusion per candidate cell. Different row offsets
// hide the grid; the stone stays inside its cell, so no neighbour search is needed.
fn cut_stone_albedo(mat:u32,ip:vec2<i32>,profile:vec4<f32>)->vec3<f32> {
    let spacing=max(5,i32(round(1.0/max(profile.y,0.02))));
    let row=i32(floor(f32(ip.y)/f32(spacing)));
    let offset=i32(rock_hash(vec2<i32>(row,97))%u32(spacing));
    let shifted=ip+vec2<i32>(offset,0);
    let tile=vec2<i32>(floor(vec2<f32>(shifted)/f32(spacing)));
    let h=rock_hash(tile+vec2<i32>(i32(mat)*31,73));
    let local=shifted-tile*spacing;
    let size_hash=rock_hash(tile+vec2<i32>(i32(mat)*19,173));
    let size=min(vec2<i32>(cut_stone_size(size_hash),cut_stone_size(size_hash>>11u)),vec2<i32>(min(spacing,i32(profile.w))));
    let jittered=vec2<i32>(spacing/2)+vec2<i32>(i32((h>>8u)%5u)-2,i32((h>>12u)%5u)-2);
    // Keep both even-sized chips and large asymmetric stones inside the cell.
    let origin=clamp(jittered-size/2,vec2<i32>(0),vec2<i32>(spacing)-size);
    let world_origin=tile*spacing+origin-vec2<i32>(offset,0);
    let world_center=world_origin+size/2;
    let q=local-origin;
    let shape=(vec2<f32>(q)+vec2<f32>(0.5))/vec2<f32>(size)*2.0-1.0;
    let inside=cut_stone_contains(q,size,size_hash);
    let base=palette(mat)*0.74;
    if !inside {return base;}
    // Low-frequency abundance changes placement only, never the pixel albedo:
    // groups of stones alternate with quiet gaps instead of uniform sprinkling.
    let group_noise=stone_noise(vec2<f32>(tile)*0.29+vec2<f32>(17,43));
    var abundance=clamp(0.75+group_noise*1.65,0.08,1.65);
    let cluster_threshold=catalog_cut_cluster_at(min(mat,catalog_count-1u));
    if cluster_threshold>0.0 {
        abundance*=smoothstep(cluster_threshold,cluster_threshold+0.2,group_noise);
    }
    // Placement and fading belong to the whole stone, never individual pixels.
    let edge_density=1.0-smoothstep(6.0,32.0,rock_face(world_center).distance+1.0);
    let populated=f32(h&255u)/255.0<min(0.95,profile.z*abundance)*edge_density;
    if !populated {return base;}
    // Check the exact pixel silhouette, including material seams and small holes.
    // Reject a partial candidate as a whole; no extra render pass or CPU mask.
    for(var y=0;y<size.y;y++) {
        for(var x=0;x<size.x;x++) {
            if cut_stone_contains(vec2<i32>(x,y),size,size_hash)&&terrain_material(world_origin+vec2<i32>(x,y))!=mat {return base;}
        }
    }
    let variation=f32((h>>24u)&3u)/3.0;
    var stone=mix(palette(mat),vec3<f32>(0.39,0.43,0.49),0.38)*(1.0+profile.x*(0.65+variation));
    // A restrained one-pixel bevel belongs to the stone, not to random grain.
    if shape.y< -0.45 {stone*=1.08;}
    if shape.y>0.45||shape.x>0.65 {stone*=0.78;}
    return mix(base,stone,edge_density);
}
@fragment fn fragment(in:VertexOut)->ScenePixel {
    // Integer-sized virtual pixels with letterboxing; never stretch to a fractional scale.
    let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
    let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
    let screen=floor((in.pos.xy-offset)/scale);
    if any(screen<vec2<f32>(0))||any(screen>=vec2<f32>(400,300)) {return scene_pixel(vec3<f32>(0.015,0.022,0.027),vec3<f32>(0),0.0,true);}
    if p.actor.z< -2.5 {
        return scene_pixel(far_objects(screen,sky_color(screen),0.0),vec3<f32>(0),0.0,false);
    }
    let tile=vec2<u32>(screen)/16u;
    let tile_header=16777216u+(tile.y*25u+tile.x)*2u;
    let tile_start=16777216u+body_pixels[tile_header];
    let tile_flags=body_pixels[tile_header+1u];
    let tile_reference=(tile_flags&0x80000000u)!=0u;
    let tile_count=tile_flags&0x7fffffffu;
    let world=floor(p.camera.xy)+screen;
    let ip=vec2<i32>(world);let data=cell(ip);
    var emission=vec3<f32>(0);var emit_radius=0.0;
    var blocked=terrain_material(ip)!=0u;
    let depth=cave_depth(world);
    let amount=water_density(ip);
    let bend=water_refraction(world,amount);
    let rear_screen=clamp(screen+bend,vec2<f32>(0),vec2<f32>(399,299));
    let rear_world=floor(p.camera.xy)+rear_screen;let rear_ip=vec2<i32>(rear_world);
    var color=backdrop(rear_world,rear_screen);
    let face=rock_face(ip);
    if data.r!=0u {
        color=palette(data.r)*(0.78+hash(ip)*0.16+hash(ip/vec2<i32>(9,3))*0.14);
        let kind=catalog_kind(data.r);let rocky=kind==1u||kind==2u||kind==6u;
        let structure=material_catalog.entries[data.r].cluster.yzw;
        var stone_blend=0.0;
        var stone_bevel=0.0;
        if p.fx.w!= -2.0&&p.fx.w!= -3.0&&kind!=254u {
            if structure.x>0.0||structure.x== -3.0 {stone_blend=1.0-smoothstep(structure.y*0.6,structure.y,face.distance);}
            else if structure.x== -1.0||structure.x== -2.0 {stone_blend=1.0;}
        }
        if structure.x== -4.0 {color=palette(data.r)*0.92;}

        if rocky&&stone_blend<0.999&&structure.x!= -4.0 {color=rock_albedo(data.r,world);}
        let distance=face.distance+1.0;
        let edge=1.0-smoothstep(1.0,7.0,distance);
        var normal=normalize(vec3<f32>(face.normal*edge,0.85));
        if rocky {normal=normalize(mix(rock_normal(data.r,world),normalize(vec3<f32>(face.normal,0.7)),edge*0.8));}
        if data.r==12u {
            let n=hash(ip);color=select(vec3<f32>(0.37,0.57,0.21),select(vec3<f32>(0.51,0.72,0.27),vec3<f32>(0.65,0.81,0.38),n<0.23),cell(ip-vec2<i32>(0,1)).r==0u);
        } else if data.r==1u||data.r==5u||data.r==10u||data.r==6u {
            for(var d=1;d<=4;d++){let m=cell(ip-vec2<i32>(0,d)).r;
                if m==12u {color=mix(vec3<f32>(0.37,0.57,0.21),vec3<f32>(0.16,0.29,0.14),f32(d)/4.0)*(0.85+hash(ip)*0.2);break;}
                if m==0u||m==2u{break;}}
        }
        // Discrete embedded stones on a quiet matrix; no fine grain overlay.
        let texture=catalog_cut_texture_at(min(data.r,catalog_count-1u));
        if texture.x>0.0&&depth>0.0&&stone_blend<0.999&&structure.x==0.0 {
            let inclusions=cut_stone_albedo(data.r,ip,texture);
            color=mix(color,inclusions,depth);
            normal=normalize(mix(normal,vec3<f32>(face.normal*edge,0.85),depth));
        }
        if stone_blend>0.0 {
            let at=ip-surface.origin.xy;
            if all(at>=vec2<i32>(1))&&all(at<vec2<i32>(511)) {
                let skin=textureLoad(stone_surface,at,0);
                let blend=stone_blend;
                color=mix(color,skin.rgb,blend);
                if p.actor.z>= -1.5 {
                    let mapped=textureLoad(stone_normals,at,0);
                    let detail=mapped.xyz*2.0-1.0;
                    // Add slopes instead of flattening the terrain rim with a front-facing micro normal.
                    let rim=face.normal*(1.0-smoothstep(0.0,5.0,face.distance))*1.15;
                    let slopes=detail.xy/max(0.15,detail.z);
                    normal=normalize(mix(normal,normalize(vec3<f32>(rim+slopes,1.0)),blend));
                    stone_bevel=mapped.a*blend;
                }
            }
        }
        var illumination=relief_light(world,normal,false,edge+stone_bevel*0.65,stone_bevel*0.5);
        // The exposed cut belongs to foreground geometry. Geological atmosphere
        // (which also sees background walls) must not gate its contour shading.
        if depth<0.1 {illumination=max(illumination,vec3<f32>(mix(0.55,0.12,p.player.z)));}
        if (rocky||data.r==5u||data.r==10u||data.r==12u)&&p.actor.z>= -1.5 {
            let soft=0.20+0.80*exp(-max(0.0,distance-1.0)/17.0);
            // One smooth falloff for every foreground edge. Rear-shoulder
            // metadata can jump at nearest-edge regions and belongs to the back.
            illumination*=soft*0.7;
            let readability=vec3<f32>(0.32,0.35,0.34)*smoothstep(0.0,1.0,p.motion.w)*depth*(0.72+0.28*exp(-distance/20.0));
            illumination=max(illumination,readability);
        }
        color*=illumination;
        if data.r==21u {color=snow_color(world,illumination);}
        if catalog_known(data.r) {let g=catalog_glow_at(data.r);emission+=g.rgb;emit_radius=max(emit_radius,g.w);}
    }
    for(var n=0u;n<u32(p.aim.w);n++){let h=houses[n];let q=ip-vec2<i32>(h.position.xy);if all(q>=vec2<i32>(0))&&all(q<vec2<i32>(h.position.zw)){let data=textureLoad(buildings,q,i32(n),0);if data.r!=0u{color=construction_color(data.r,ip,false)*lamp(world,false);emission=vec3<f32>(0);blocked=true;}if data.a!=0u{color=construction_color(8u,ip,false)*lamp(world,false);emission=vec3<f32>(0);blocked=true;}}}
    if data.r==0u&&depth>0.5&&p.actor.z>= -1.5 {
        let sky_light=sky_at(world);let shaft=max(0.0,sky_light.x-sky_light.y*0.25);
        let dust=0.75+hash(vec2<i32>(floor(world/4.0)))*0.25;
        color+=mix(vec3<f32>(1.0,0.88,0.63),vec3<f32>(0.48,0.65,1),p.player.z)*shaft*0.065*dust;
    }
    if data.r!=0u&&data.b!=0u {
        let rgb=vec3<f32>(f32((data.b>>16u)&255u),f32((data.b>>8u)&255u),f32(data.b&255u))/255.0;
        color=rgb*max(vec3<f32>(0.06),surface_light(world,rock_normal(data.r,world),false));
    }
    if catalog_kind(data.r)==18u||catalog_kind(data.r)==19u {
        let m=data.r;let t=p.player.w;let lava=catalog_kind(m)==18u;
        let flow=sin(world.x*0.12+world.y*0.07-t*select(1.8,0.35,lava))+sin(world.x*0.035-world.y*0.09+t*0.24);
        let crust=smoothstep(0.2,1.3,flow+hash(ip/3)*0.4);
        let base=palette(m);
        color=select(base*(0.70+0.18*flow),mix(vec3<f32>(0.32,0.035,0.018),base,crust),lava);
        if cell(ip-vec2<i32>(0,1)).r!=m {color=mix(color,select(vec3<f32>(0.78,1,0.38),vec3<f32>(1,0.73,0.16),lava),0.6);}
        let g=catalog_glow_at(m);emission=g.rgb*select(0.7,0.35+0.65*crust,lava);emit_radius=g.w;
    }
    // Inverse sampling at pixel centres avoids forward-raster holes and blurred
    // rotated textures. Grain/bark coordinates stay attached to the physical body.
    // CPU orders rear trees (-1), actor-plane props (0), front trees (+1).
    // Opaque texels: the final matching object is the only visible contributor.
    // Traverse front to back and skip lighting for everything behind it.
    if p.fx.x>0.5&&p.fx.y>0.0 {for(var j=0u;j<tile_count;j++){let b=rigids[body_pixels[tile_start+j]];if b.texture_origin.w<0.5{color=body_trail(b,world,ip,color);}}}
    var actor_opaque=false;
    for(var j=0u;j<tile_count;j++){let index=select(tile_count-1u-j,j,tile_reference);let b=rigids[body_pixels[tile_start+index]];if b.texture_origin.w>= -0.5&&b.texture_origin.w<0.5&&(b.shape.w!=7.0||terrain_material(ip)==0u)&&rigid_visible(b,world+vec2<f32>(0.5)){actor_opaque=true;color=body_motion_core(b,world,ip,color);emission=vec3<f32>(0);emit_radius=0.0;
if b.texture_origin.w>=-0.5{blocked=true;}
if b.glow.w>0.0&&b.glow_shape.y<0.5&&(terrain_material(ip)==0u||b.texture_origin.w>0.5){emission=display_to_linear(b.glow.rgb)*b.glow.w;emit_radius=b.glow_shape.x;color=max(color,b.glow.rgb*min(1.0,b.glow.w));}
if !tile_reference{break;}}}
    if !actor_opaque {
    let rear_tile=vec2<u32>(rear_screen)/16u;
    let rear_header=16777216u+(rear_tile.y*25u+rear_tile.x)*2u;
    let rear_start=16777216u+body_pixels[rear_header];let rear_flags=body_pixels[rear_header+1u];
    let rear_count=rear_flags&0x7fffffffu;let rear_reference=(rear_flags&0x80000000u)!=0u;
    for(var j=0u;j<rear_count;j++){
        let index=select(rear_count-1u-j,j,rear_reference);let b=rigids[body_pixels[rear_start+index]];
        if b.texture_origin.w< -0.5&&(b.shape.w!=7.0||terrain_material(ip)==0u)&&rigid_visible(b,rear_world+vec2<f32>(0.5)){
            color=body_color(b,rear_world,rear_ip);emission=vec3<f32>(0);emit_radius=0.0;
            if b.glow.w>0.0&&b.glow_shape.y<0.5&&terrain_material(ip)==0u{
                emission=display_to_linear(b.glow.rgb)*b.glow.w;emit_radius=b.glow_shape.x;color=max(color,b.glow.rgb*min(1.0,b.glow.w));
            }
            if !rear_reference{break;}
        }
    }
    }
    if amount>0.025&&data.r==0u {
        let illumination=lamp(world,false);
        let chunk=ip/128;let slot=(chunk.y%8)*8+chunk.x%8;let local=ip%128;
        let kind=water[6291456u+u32(slot*16384+local.y*128+local.x)]>>24u;
        var tint=material_catalog.water_tint.rgb;var radiance=display_to_linear(material_catalog.water_glow.rgb)*material_catalog.water_glow.w;var radius=material_catalog.options.y;
        if kind>=64u&&kind<catalog_count {tint=catalog_visual_at(kind).rgb/255.0;let g=catalog_glow_at(kind);radiance=g.rgb;radius=g.w;}
        color=mix(color,tint*illumination,smoothstep(0.025,0.75,amount)*0.72);
        if any(radiance>vec3<f32>(0)){emission+=radiance*clamp(amount,0.0,1.0);emit_radius=max(emit_radius,radius);}
        if water_density(ip-vec2<i32>(0,1))<0.08&&amount>0.16 {
            color+=vec3<f32>(0.1,0.25,0.3)*illumination;
            let ripple=sin(world.x*0.17+p.player.w*2.3)*1.5+sin(world.x*0.41-p.player.w*1.8)*0.65+surface_wave_height(ip)*5.0;
            var reflection=vec3<f32>(0);
            for(var n=0u;n<u32(lighting.info.x);n++){
                let l=lighting.sources[n];let delta=world-l.position.xy;
                if delta.y<=0.0||length(delta)>=l.position.z||liquid(vec2<i32>(l.position.xy))>0.15&&(l.color.w<1.5||l.color.w>4.5){continue;}
                let strength=pow(1.0-length(delta)/l.position.z,2.0)*l.position.w;
                let streak=exp(-abs(delta.x+ripple)/max(3.0,delta.y*0.16));
                reflection+=l.color.rgb*strength*streak*0.65;
            }
            let sun=sky_at(world);reflection+=vec3<f32>(0.7,0.83,0.85)*sun.x*(0.12+0.18*max(0.0,sin(world.x*0.22+p.player.w*1.5)));
            color+=reflection*clamp(illumination,vec3<f32>(0),vec3<f32>(1));
        }
    }
    // All actors share this insertion point: after the rear/prop plane and
    // before foreground bodies, building facades and atmospheric fire.
    for(var n=0u;n<u32(p.enemy_info.x);n++) {
        let e=p.enemies[n];let kind=min(7u,u32(e.data.z));
        color=sprite_trail(world,e.data.xy,p.enemy_velocity[n].xy,kind+1u,u32(e.data.w)&31u,(u32(e.data.w)&32u)!=0u,e.motion.w,color);
        let sprite_layout=catalog_actor_geometry[kind+1u];let size=vec2<i32>(sprite_layout.xy);
        var q=vec2<i32>(world-floor(e.data.xy))+vec2<i32>(catalog_actor_body[kind+1u].zw);
        if any(q<vec2<i32>(0))||any(q>=size){continue;}
        let code=u32(e.data.w);let frame=code&31u;if frame>=sprite_layout.z{continue;}
        if (code&32u)!=0u{q.x=size.x-1-q.x;}
        let rgba=actor_atlas[sprite_layout.w+frame*u32(size.x*size.y)+u32(q.y*size.x+q.x)];
        if (rgba>>24u)==0u{continue;}
        var tint=vec3<f32>(f32((rgba>>16u)&255u),f32((rgba>>8u)&255u),f32(rgba&255u))/255.0;
        tint=mix(tint,vec3<f32>(0.65,0.15,0.025),e.motion.y*0.32);
        tint=mix(tint,vec3<f32>(1,0.55,0.42),min(0.75,e.motion.z/0.18));
        let alpha=e.motion.w*f32(rgba>>24u)/255.0;
        color=mix(color,sprite_motion_core(world,e.data.xy,p.enemy_velocity[n].xy,kind+1u,frame,(code&32u)!=0u,tint*clamp(lamp(world,false),vec3<f32>(0.4),vec3<f32>(1.15)),color),alpha);
        emission*=1.0-alpha;blocked=blocked||alpha>0.5;
    }
    color=sprite_trail(world,p.player.xy,p.motion.xy,0u,u32(p.actor.x),p.actor.w<0.0,1.0,color);
    let guide=catalog_actor_geometry[0];
    let actor_pixel=vec2<i32>(world-floor(p.player.xy)+catalog_actor_body[0].zw);
    if all(actor_pixel>=vec2<i32>(0))&&all(actor_pixel<vec2<i32>(guide.xy)){
      let frame=u32(p.actor.x);let row=select(0u,1u,p.actor.w<0.0);
      let rgba=actor_atlas[(u32(actor_pixel.y)+row*guide.y)*u32(p.actor.y)+frame*guide.x+u32(actor_pixel.x)];
      if rgba!=0u{emission=vec3<f32>(0);blocked=true;let body=vec3<f32>(f32((rgba>>16u)&255u),f32((rgba>>8u)&255u),f32(rgba&255u))/255.0;color=sprite_motion_core(world,p.player.xy,p.motion.xy,0u,frame,p.actor.w<0.0,body*clamp(lamp(world,false),vec3<f32>(0.4),vec3<f32>(1.15)),color);}
    }
    let hand=p.player.xy+vec2<f32>(0,9);let direction=select(vec2<f32>(sign(p.actor.w),0),normalize(p.aim.xy-hand+vec2<f32>(0.001)),abs(p.actor.w)>1.5);let swing=select(0.0,sin(p.hud.z/0.2*3.14159)*1.2,p.hud.y==4.0||p.hud.y==5.0);let axis=vec2<f32>(direction.x*cos(swing)-direction.y*sin(swing),direction.x*sin(swing)+direction.y*cos(swing));let weapon_delta=world-hand;let along=dot(weapon_delta,axis);let across=dot(weapon_delta,vec2<f32>(-axis.y,axis.x));
    if (p.grab.z<0.5||p.grab.z>1.5)&&along>2.0&&along<13.0&&abs(across)<1.1{color=select(vec3<f32>(0.42,0.46,0.47),vec3<f32>(0.5,0.32,0.14),p.hud.y==4.0||p.hud.y==5.0)*max(vec3<f32>(0.5),lamp(world,false));}
    if p.hud.y==7.0&&p.grab.z<0.5&&along>8.0&&along<13.0&&abs(across)<1.2{color=vec3<f32>(0.34,0.80,0.95)*max(vec3<f32>(0.5),lamp(world,false));}
    if p.grab.z<0.5&&(p.hud.y==4.0||p.hud.y==5.0)&&along>11.0&&along<15.0&&abs(across)<select(3.0,5.0,p.hud.y==5.0){color=vec3<f32>(0.62,0.67,0.69)*max(vec3<f32>(0.5),lamp(world,false));}
    if p.hud.y==8.0 {
        if along>8.0&&along<16.0&&abs(across)>1.2&&abs(across)<2.8 {
            color=vec3<f32>(1.0,0.52,0.12);emission=vec3<f32>(0.75,0.24,0.025);emit_radius=2.0;
        }
        if p.grab.z>1.5 {
            let start=hand+direction*14.0;let delta=p.grab.xy-start;
            let t=clamp(dot(world-start,delta)/max(0.001,dot(delta,delta)),0.0,1.0);
            let dist=length(world-start-delta*t);
            if dist<0.85&&t>0.0&&t<1.0 {
                color=vec3<f32>(1.0,0.66,0.22);emission=vec3<f32>(1.2,0.42,0.04);emit_radius=2.0;
            }
        }
    }
    // Opaque texels: the final matching object is the only visible contributor.
    // Traverse front to back and skip lighting for everything behind it.
    if p.fx.x>0.5&&p.fx.y>0.0 {for(var j=0u;j<tile_count;j++){let b=rigids[body_pixels[tile_start+j]];if b.texture_origin.w>0.5{color=body_trail(b,world,ip,color);}}}
    for(var j=0u;j<tile_count;j++){let index=select(tile_count-1u-j,j,tile_reference);let b=rigids[body_pixels[tile_start+index]];if b.texture_origin.w>0.5&&(b.shape.w!=7.0||terrain_material(ip)==0u)&&rigid_visible(b,world+vec2<f32>(0.5)){color=body_motion_core(b,world,ip,color);emission=vec3<f32>(0);emit_radius=0.0;
if b.texture_origin.w>=-0.5{blocked=true;}
if b.glow.w>0.0&&b.glow_shape.y<0.5&&(terrain_material(ip)==0u||b.texture_origin.w>0.5){emission=display_to_linear(b.glow.rgb)*b.glow.w;emit_radius=b.glow_shape.x;color=max(color,b.glow.rgb*min(1.0,b.glow.w));}
if !tile_reference{break;}}}
    for(var n=0u;n<u32(p.aim.w);n++){let h=houses[n];let q=ip-vec2<i32>(h.position.xy);if all(q>=vec2<i32>(0))&&all(q<vec2<i32>(h.position.zw)){let d=textureLoad(buildings,q,i32(n),0);if h.state.y<0.5&&h.state.z<0.5&&d.b!=0u{emission=vec3<f32>(0);blocked=true;color=construction_color(d.b,ip,false)*lamp(world,false);let window=(abs(f32(q.x)-h.position.z*0.25)<6.0||abs(f32(q.x)-h.position.z*0.75)<6.0)&&q.y>=23&&q.y<35;if window{color=select(vec3<f32>(0.23,0.36,0.37),vec3<f32>(0.57,0.42,0.26),q.y==23||q.y==34||q.x%6==0)*lamp(world,false);}}
 if d.a!=0u&&h.state.y<0.5{emission=vec3<f32>(0);blocked=true;color=construction_color(8u,ip,false)*lamp(world,false);}
 }}
    // Flames use the body bins, independently of the point-light budget.
    if !blocked {for(var j=0u;j<tile_count;j++){let b=rigids[body_pixels[tile_start+j]];if b.glow_shape.y<0.5{continue;}let pos=b.pose.xy-vec2<f32>(0,5);let q=world-floor(pos);if abs(q.x)<=1.0&&q.y>=-2.0&&q.y<=1.0&&liquid(vec2<i32>(pos))<0.15{let tint=select(vec3<f32>(1,0.64,0.23),b.glow.rgb,b.glow.w>0.0);color=mix(tint,vec3<f32>(1),0.25);emission=display_to_linear(tint)*b.glow.w;emit_radius=b.glow_shape.x;}}}
    for(var n=0u;n<u32(lighting.info.x);n++){
        let light=lighting.sources[n];if light.color.w<1.5||light.color.w>3.5{continue;}
        let d=world-light.position.xy;let distance=length(d);
        if !blocked&&light.color.w>2.5&&data.r==0u {
            let remaining=clamp(light.position.w/6.0,0.0,1.0);
            let radius=(1.0-pow(remaining,0.625))*light.position.z*0.5;
            let wave=exp(-abs(distance-radius)/1.6)*sqrt(remaining)*0.13;
            color+=mix(light.color.rgb,vec3<f32>(0.75,0.81,0.85),0.7)*wave;
        }
        if !blocked&&data.r==0u&&distance<light.position.z*0.24 {
            color+=light.color.rgb*light.position.w*exp(-distance/5.0)*0.16;
            if abs(d.x)+abs(d.y)<1.5&&light.position.w>1.5 {color=vec3<f32>(1,0.95,0.73);}
        }
    }
    let cross=abs(world-floor(p.aim.xy));
    let gas=gas_at(ip);
    if gas.x>0.008&&data.r==0u&&!blocked&&!foreground_covers(in.pos.xy) {
        let heat=max(0.0,gas.y);let flame=smoothstep(0.045,0.5,heat);let grey=select(vec3<f32>(0.13,0.14,0.15),vec3<f32>(0.68,0.73,0.76),gas.y< -0.01);
        color=mix(color,grey*clamp(lamp(world,true),vec3<f32>(0.22),vec3<f32>(1.8)),clamp(gas.x*(1.0-flame)*0.62,0.0,0.8));
        let fire_gradient=smoothstep(0.25,1.0,heat);
        var firecolor=select(mix(vec3<f32>(1.0,0.16,0.015),vec3<f32>(1.0,0.92,0.55),fire_gradient),mix(material_catalog.fire.rgb*0.35,mix(material_catalog.fire.rgb,vec3<f32>(1),0.5),fire_gradient),any(abs(material_catalog.fire.rgb-vec3<f32>(1))>vec3<f32>(0.001)));
        let raw_kind=gas_kind(ip);let kind=select(raw_kind,22u,raw_kind==0u);var radiance=display_to_linear(firecolor*material_catalog.fire.rgb)*material_catalog.fire.w;var radius=material_catalog.options.x;
        if catalog_known(kind)&&catalog_kind(kind)==254u {
            let tint=palette(kind);firecolor=mix(tint*0.35,mix(tint,vec3<f32>(1),0.4),fire_gradient);
            let g=catalog_glow_at(kind);radiance=g.rgb*mix(0.35,1.0,fire_gradient);radius=g.w;
            let plasma=material_catalog.entries[kind].cluster;
            if plasma.w>0.5 {
                let lo=u32(plasma.y);let hi=u32(plasma.z);
                let a=vec3<f32>(f32((lo>>16u)&255u),f32((lo>>8u)&255u),f32(lo&255u))/255.0;
                let b=vec3<f32>(f32((hi>>16u)&255u),f32((hi>>8u)&255u),f32(hi&255u))/255.0;
                firecolor=mix(a,b,fire_gradient)*tint;
                radiance=display_to_linear(firecolor)*g.rgb;
            }
        }
        let visible_flame=flame*min(1.0,gas.x*1.8);
        color=mix(color,firecolor,visible_flame);
        emission+=radiance*visible_flame;emit_radius=max(emit_radius,radius);
    }
    if p.actor.z>=0.0&&((cross.x==0.0&&cross.y>=2.0&&cross.y<=4.0)||(cross.y==0.0&&cross.x>=2.0&&cross.x<=4.0)){color=vec3<f32>(0.9,0.8,0.5);emission=vec3<f32>(0);blocked=true;}
    if p.actor.z>=0.0 {
    if screen.y>=281.0&&screen.y<298.0&&screen.x>=116.0&&screen.x<284.0{
      emission=vec3<f32>(0);blocked=true;let slot=floor((screen.x-116.0)/21.0);let q=vec2<f32>((screen.x-116.0)%21.0,screen.y-281.0);color=vec3<f32>(0.055,0.065,0.08);if q.x<1.0||q.x>19.0||q.y<1.0||q.y>15.0{color=select(vec3<f32>(0.22,0.26,0.29),vec3<f32>(0.93,0.75,0.31),slot==p.hud.y);}
      if q.x>=5.0&&q.x<=15.0&&abs(q.y-8.0)<1.5{color=vec3<f32>(0.52,0.59,0.61);}
      if slot==1.0&&length(q-vec2<f32>(10,8))<4.0{color=vec3<f32>(0.3,0.45,0.22);}
      if slot==3.0&&q.x>12.0&&abs(q.y-8.0)<3.0{color=vec3<f32>(1,0.43,0.08);}
      if (slot==4.0||slot==5.0)&&q.x>12.0&&q.x<16.0&&abs(q.y-8.0)<select(4.0,6.0,slot==5.0){color=vec3<f32>(0.65,0.69,0.71);}
      if slot==7.0&&q.x>11.0&&abs(q.y-8.0)<3.0{color=vec3<f32>(0.35,0.83,1.0);}
      if slot==6.0&&q.x>6.0&&q.x<14.0&&q.y>4.0&&q.y<12.0{color=vec3<f32>(0.77,0.15,0.09);}
    }
    if screen.x>=8.0&&screen.x<90.0&&screen.y>=8.0&&screen.y<15.0{emission=vec3<f32>(0);blocked=true;color=vec3<f32>(0.08,0.09,0.1);if screen.x>9.0&&screen.x<9.0+clamp(p.hud.x,0.0,100.0)*0.8&&screen.y>9.0&&screen.y<13.0{color=vec3<f32>(0.75,0.17,0.16);}}
    if p.hud.w<9.8&&screen.x>=8.0&&screen.x<90.0&&screen.y>=17.0&&screen.y<21.0{emission=vec3<f32>(0);blocked=true;color=vec3<f32>(0.07,0.1,0.13);if screen.x<8.0+p.hud.w*8.2{color=vec3<f32>(0.23,0.65,0.85);}}
    }
    if sky.sun.w>0.5 {color=vec3<f32>(sky_at(world).x);emission=vec3<f32>(0);}
    if p.fx.w>0.5 {color=vec3<f32>(water_density(ip));emission=vec3<f32>(0);}
    // Palette values above are display colors. Surface sRGB performs the final encoding.
    return scene_pixel(color,emission,emit_radius,blocked);
}
struct ParticleOut { @builtin(position) pos:vec4<f32>, @location(0) color:vec3<f32>, @location(1) uv:vec2<f32>, @location(2) @interpolate(flat) leaf:u32, @location(3) emission:vec4<f32>, @location(4) local:vec2<f32>, @location(5) @interpolate(flat) trail:vec2<f32>, @location(6) @interpolate(flat) opacity:f32, @location(7) @interpolate(flat) footprint:vec2<f32>, @location(8) @interpolate(flat) owner:f32 };
@vertex fn particle_vertex(@builtin(vertex_index) vi:u32,@builtin(instance_index) ii:u32)->ParticleOut {
    let corners=array<vec2<f32>,6>(vec2<f32>(0,0),vec2<f32>(1,0),vec2<f32>(0,1),vec2<f32>(0,1),vec2<f32>(1,0),vec2<f32>(1,1));
    var world=grains[ii].data.xy;let material=u32(grains[ii].data.z);
    if material==65535u{return ParticleOut(vec4<f32>(-4,-4,0,1),vec3<f32>(0),vec2<f32>(0),255u,vec4<f32>(0,0,0,-1),vec2<f32>(0),vec2<f32>(0),0.0,vec2<f32>(1),0.0);}
    let rooted=material>=1024u&&material<5120u;let algae=material==66u;
    var plant_root=vec2<i32>(floor(world))+vec2<i32>(0,1);
    if rooted {let encoded=material-1024u;var dx=i32(encoded&63u);if dx>=32{dx-=64;}plant_root=vec2<i32>(floor(world))+vec2<i32>(dx,i32((encoded>>6u)&63u));}
    var aquatic_visibility=1.0;
    if rooted {
        // Continuous depth response instead of a binary replacement of every
        // blade when a fraction of the first water cell becomes wet.
        let near=smoothstep(0.0,1.0,liquid(plant_root-vec2<i32>(0,1)));
        let middle=smoothstep(0.0,1.0,liquid(plant_root-vec2<i32>(0,4)));
        let deep=smoothstep(0.0,1.0,liquid(plant_root-vec2<i32>(0,12)));
        let bend=near*0.25+middle*0.65+deep*0.10;
        aquatic_visibility=1.0-deep;
        let anchor=vec2<f32>(plant_root)-vec2<f32>(0,1);
        let delta=world-anchor;let side=select(-1.0,1.0,hash(plant_root+vec2<i32>(17,29))>0.5);
        let pressed=vec2<f32>(side*length(delta),-min(1.5,abs(delta.y)*0.12));
        world=anchor+mix(delta,pressed,bend);
    }
    if rooted&&aquatic_visibility<=0.0 {return ParticleOut(vec4<f32>(-4,-4,0,1),vec3<f32>(0),vec2<f32>(0),255u,vec4<f32>(0,0,0,-1),vec2<f32>(0),vec2<f32>(0),0.0,vec2<f32>(1),0.0);}
    if algae {
        aquatic_visibility=smoothstep(0.2,1.0,liquid(plant_root-vec2<i32>(0,4)));
        if aquatic_visibility<=0.0 {return ParticleOut(vec4<f32>(-4,-4,0,1),vec3<f32>(0),vec2<f32>(0),255u,vec4<f32>(0,0,0,-1),vec2<f32>(0),vec2<f32>(0),0.0,vec2<f32>(1),0.0);}
    }
    let is_insect=grains[ii].data.z>=58.0&&grains[ii].data.z<=61.0;let is_leaf=u32(grains[ii].data.z)==14u;let is_bubble=grains[ii].data.z>=53.0&&grains[ii].data.z<=55.0;
    let trail=motion_vector(grains[ii].motion.xy);
    var size=select(select(vec2<f32>(1),vec2<f32>(3),is_leaf||is_insect),vec2<f32>(clamp(grains[ii].motion.z,1.0,3.0)),is_bubble);
    if is_insect&&u32(grains[ii].data.z)%2u==0u {size=vec2<f32>(2);}
    if algae {size=vec2<f32>(ALGAE_WIDTH,ALGAE_MIN_HEIGHT+floor(hash(plant_root+vec2<i32>(37,17))*ALGAE_HEIGHT_COUNT));}
    let local=min(vec2<f32>(0),-trail)+corners[vi]*(size+abs(trail));
    var sprite_offset=select(select(vec2<f32>(0),vec2<f32>(-1,-2),is_leaf),vec2<f32>(-1),is_insect);
    if algae {sprite_offset=vec2<f32>(-floor(ALGAE_WIDTH*0.5),-size.y+1.0);}
    let pixel=floor(world)-floor(p.camera.xy)+sprite_offset+local;
    let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
    let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
    let ndc=(pixel*scale+offset)/p.camera.zw*2.0-1.0;
    var color=palette(material);
    if (material<49u||catalog_known(material))&&material!=21u {color*=lamp(world,false);}
    if material==21u {color=snow_color(world,lamp(world,false));}
    if (material==14u||material==16u)&&grains[ii].data.w>255.0 {let rgb=u32(grains[ii].data.w);color=vec3<f32>(f32(rgb>>16u),f32((rgb>>8u)&255u),f32(rgb&255u))/255.0*lamp(world,false);}
    if material==17u {let heat=clamp(grains[ii].data.w,0.0,1.0);color=mix(color,vec3<f32>(1.0,0.22,0.025),heat*heat);}
    if material==49u {color=mix(vec3<f32>(0.7,0.08,0.015),vec3<f32>(1,0.93,0.53),clamp(grains[ii].data.w*2.5,0.0,1.0));}
    if material>=50u{color=select(vec3<f32>(1.0,0.72,0.18),vec3<f32>(0.8,0.12,0.06),material==52u);}
    if material==56u||material==57u {color=vec3<f32>(0.58,0.77,0.85);}
    if is_bubble {color=select(select(vec3<f32>(0.68,0.86,0.92),vec3<f32>(1,0.62,0.22),material==54u),vec3<f32>(0.75,0.94,0.35),material==55u);}
    var leaf=select(select(0u,1u+u32(grains[ii].data.w)%4u,is_leaf),9u+material-53u,is_bubble);
    if material==56u||material==57u {leaf=12u+material-56u;}
    if is_insect {
        leaf=15u+((material-58u)%2u)*2u+u32(floor(grains[ii].motion.w/32.0))%2u;
        let rgb=u32(grains[ii].data.w);let tint=vec3<f32>(f32(rgb>>16u),f32((rgb>>8u)&255u),f32(rgb&255u))/255.0;
        color=select(vec3<f32>(0.08,0.095,0.06),tint,material%2u==1u)*lamp(world,false);
        if grains[ii].motion.z>0.0{color=max(color,tint*min(1.0,grains[ii].motion.z));}
    }
    if is_leaf {
        let rgb=u32(grains[ii].data.w);
        if catalog_is_needle(rgb) {leaf+=4u;}
    }
    if rooted||algae {
        let rgb=u32(grains[ii].data.w);
        color=vec3<f32>(f32(rgb>>16u),f32((rgb>>8u)&255u),f32(rgb&255u))/255.0*lamp(world-select(vec2<f32>(0),vec2<f32>(0,size.y*0.5),algae),false);
        leaf=select(22u,21u,algae);
    }
    if material==65u {color=vec3<f32>(0.53,0.88,1.0)*max(vec3<f32>(0.3),lamp(world,false));}
    if material==63u {leaf=19u;color=vec3<f32>(0.95,0.06,0.12)*max(vec3<f32>(0.35),lamp(world,false));}
    if material==64u {leaf=20u;color=vec3<f32>(1,0.86,0.58)*max(vec3<f32>(0.35),lamp(world,false));}
    var glow=vec4<f32>(0,0,0,-1);
    if catalog_known(material)&&catalog_kind(material)!=255u {let g=catalog_glow_at(material);let heat=select(1.0,pow(clamp(grains[ii].data.w,0.0,1.0),2.0),material==17u);glow=vec4<f32>(g.rgb*heat,g.w);if !any(glow.rgb>vec3<f32>(0)){glow.a=-1.0;}}
    if material==49u {glow=vec4<f32>(display_to_linear(color*material_catalog.fire.rgb)*material_catalog.fire.w*clamp(grains[ii].data.w*3.0,0.0,1.0),material_catalog.options.x);}
    if material==54u && grains[ii].motion.w>0.0 && any(catalog_glow_at(18u).rgb>vec3<f32>(0)) {glow=vec4<f32>(catalog_glow_at(18u).rgb*4.0*grains[ii].motion.w*smoothstep(0.0,0.2,grains[ii].data.w),min(6.0,catalog_glow_at(18u).w));}
    if is_insect&&grains[ii].motion.z>0.0 {
        let rgb=u32(grains[ii].data.w);let tint=vec3<f32>(f32(rgb>>16u),f32((rgb>>8u)&255u),f32(rgb&255u))/255.0;
        glow=vec4<f32>(display_to_linear(tint)*grains[ii].motion.z,grains[ii].motion.w%32.0);
    }
    // Authoritative GPU water hides the hot core and emission in the current frame;
    // asynchronous swept feedback removes its CPU state on a fixed simulation tick.
    if material==49u {let at=vec2<i32>(floor(world));let fill=liquid(at);if fill>0.04&&world.y>=f32(at.y)+1.0-min(1.0,fill){glow=vec4<f32>(0,0,0,-1);leaf=255u;}}
    var plant_motion=trail;
    if algae {
        let q=plant_root-vec2<i32>(0,1);let chunk=q/128;let cell=q%128;
        let at=u32(((chunk.y%8)*8+chunk.x%8)*16384+cell.y*128+cell.x);
        let current=clamp(bitcast<f32>(water[1048576u+at]),-240.0,240.0);
        plant_motion=vec2<f32>(hash(plant_root+vec2<i32>(11,53))*6.2831853,(grains[ii].data.z-66.0)*5.0-1.3+clamp(current*0.006,-0.7,0.7));
    }
    return ParticleOut(vec4<f32>(ndc*vec2<f32>(1,-1),0,1),display_to_linear(color),corners[vi],leaf,glow,local,plant_motion,select(aquatic_visibility,0.32*smoothstep(0.0,0.15,grains[ii].data.w),is_bubble),size,select(0.0,grains[ii].data.w,material==21u));
}
// Actor-plane particles are hidden by actual opaque texels, not by the
// rectangular bounds of a foreground canopy. Reuse the existing screen bins.
fn motion_vector(velocity:vec2<f32>)->vec2<f32> {
    let speed=length(velocity);
    if p.fx.x<0.5||speed<=60.0{return vec2<f32>(0);}
    return velocity*min(0.04,14.0/max(0.001,speed))*smoothstep(60.0,180.0,speed);
}
fn sprite_texel(world:vec2<f32>,origin:vec2<f32>,kind:u32,frame:u32,mirror:bool)->u32 {
    let geometry=catalog_actor_geometry[kind];let size=vec2<i32>(geometry.xy);
    var q=vec2<i32>(world-floor(origin))+vec2<i32>(catalog_actor_body[kind].zw);
    if any(q<vec2<i32>(0))||any(q>=size)||frame>=geometry.z{return 0u;}
    if kind==0u {
        let row=select(0u,1u,mirror);
        return actor_atlas[(u32(q.y)+row*geometry.y)*u32(p.actor.y)+frame*geometry.x+u32(q.x)];
    }
    if mirror{q.x=size.x-1-q.x;}
    return actor_atlas[geometry.w+frame*u32(size.x*size.y)+u32(q.y*size.x+q.x)];
}
fn sprite_trail(world:vec2<f32>,origin:vec2<f32>,velocity:vec2<f32>,kind:u32,frame:u32,mirror:bool,opacity:f32,base:vec3<f32>)->vec3<f32> {
    let trail=motion_vector(velocity);
    if dot(trail,trail)<0.001||opacity<=0.0{return base;}
    let size=vec2<f32>(catalog_actor_geometry[kind].xy);
    let local=world-floor(origin)+catalog_actor_body[kind].zw;
    if any(local<min(vec2<f32>(0),-trail)-vec2<f32>(1))||any(local>size+max(vec2<f32>(0),-trail)+vec2<f32>(1)){return base;}
    if terrain_material(vec2<i32>(world))!=0u{return base;}
    var sum=vec3<f32>(0);var weight=0.0;
    for(var n=1;n<=5;n++) {
        let t=f32(n)/5.0;
        let rgba=sprite_texel(world,origin-trail*t,kind,frame,mirror);
        let alpha=f32(rgba>>24u)/255.0;
        if alpha>0.0 {
            let w=(1.0-t*0.7)*alpha/5.0;
            sum+=vec3<f32>(f32((rgba>>16u)&255u),f32((rgba>>8u)&255u),f32(rgba&255u))/255.0*w;
            weight+=w;
        }
    }
    if weight<=0.0{return base;}
    return mix(base,sum/weight*clamp(lamp(world,false),vec3<f32>(0.4),vec3<f32>(1.15)),weight*0.85*opacity);
}
fn sprite_motion_core(world:vec2<f32>,origin:vec2<f32>,velocity:vec2<f32>,kind:u32,frame:u32,mirror:bool,core:vec3<f32>,background:vec3<f32>)->vec3<f32> {
    let trail=motion_vector(velocity);
    if dot(trail,trail)<0.25{return core;}
    let illumination=clamp(lamp(world,false),vec3<f32>(0.4),vec3<f32>(1.15));
    var result=core*0.4;
    for(var n=1;n<=2;n++) {
        let rgba=sprite_texel(world,origin-trail*f32(n)*0.5,kind,frame,mirror);
        let rgb=vec3<f32>(f32((rgba>>16u)&255u),f32((rgba>>8u)&255u),f32(rgba&255u))/255.0;
        let sample_color=mix(background,rgb*illumination,f32(rgba>>24u)/255.0);
        result+=sample_color*select(0.35,0.25,n==2);
    }
    return result;
}
fn body_motion_core(b:Rigid,world:vec2<f32>,ip:vec2<i32>,background:vec3<f32>)->vec3<f32> {
    let core=body_color(b,world,ip);
    if p.fx.x<0.5||b.motion.w<=0.0{return core;}
    let speed=length(b.motion.xy)+abs(b.motion.z)*length(b.shape.xy)*0.5;
    if speed<=60.0{return core;}
    let strength=smoothstep(60.0,180.0,speed);
    let shutter=min(0.04,14.0/max(0.001,speed));
    var result=core*0.4;
    for(var n=1;n<=2;n++) {
        let dt=shutter*f32(n)*0.5;let a=b.motion.z*dt;
        var past=b;past.details.y+=14.0;past.details.z+=14.0;
        past.pose=vec4<f32>(b.pose.xy-b.motion.xy*dt,b.pose.z*cos(a)+b.pose.w*sin(a),b.pose.w*cos(a)-b.pose.z*sin(a));
        var sample_color=background;
        if rigid_visible(past,world+vec2<f32>(0.5)){sample_color=body_color(past,world,ip);}
        result+=sample_color*select(0.35,0.25,n==2);
    }
    return mix(core,result,strength);
}
fn body_trail(b:Rigid,world:vec2<f32>,ip:vec2<i32>,base:vec3<f32>)->vec3<f32>{
    let speed=length(b.motion.xy)+abs(b.motion.z)*length(b.shape.xy)*0.5;
    if b.motion.w<=0.0||speed<=60.0||terrain_material(ip)!=0u||rigid_visible(b,world+vec2<f32>(0.5)){return base;}
    let shutter=0.04*min(1.0,14.0/max(0.001,speed*0.04));
    var weight=0.0;var sampled=b;
    for(var n=1;n<=5;n++){
        let t=f32(n)/5.0;let dt=shutter*t;let a=b.motion.z*dt;
        var past=b;past.details.y+=14.0;past.details.z+=14.0;past.pose=vec4<f32>(b.pose.xy-b.motion.xy*dt,b.pose.z*cos(a)+b.pose.w*sin(a),b.pose.w*cos(a)-b.pose.z*sin(a));
        if rigid_visible(past,world+vec2<f32>(0.5)){weight+=(1.0-t*0.7)/5.0;sampled=past;}
    }
    if weight<=0.0{return base;}
    return mix(base,body_color(sampled,world,ip),weight*0.85*smoothstep(60.0,180.0,speed));
}
fn foreground_covers_except(position:vec2<f32>,owner:f32)->bool {
    let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
    let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
    let screen=floor((position-offset)/scale);
    if any(screen<vec2<f32>(0))||any(screen>=vec2<f32>(400,300)){return false;}
    let tile=vec2<u32>(screen)/16u;
    let header=16777216u+(tile.y*25u+tile.x)*2u;
    let start=16777216u+body_pixels[header];let count=body_pixels[header+1u]&0x7fffffffu;
    let world=floor(p.camera.xy)+screen;
    for(var j=0u;j<count;j++){
        let b=rigids[body_pixels[start+count-1u-j]];
        if b.texture_origin.w<=0.5{break;}
        if owner>0.0&&b.details.x==owner {continue;}
        if b.shape.w==7.0&&terrain_material(vec2<i32>(world))!=0u{continue;}
        if rigid_visible(b,world+vec2<f32>(0.5)){return true;}
    }
    return false;
}
fn foreground_covers(position:vec2<f32>)->bool{return foreground_covers_except(position,0.0);}
fn facade_covers(world:vec2<i32>)->bool {
    for(var n=0u;n<u32(p.aim.w);n++) {
        let h=houses[n];let q=world-vec2<i32>(h.position.xy);
        if any(q<vec2<i32>(0))||any(q>=vec2<i32>(h.position.zw)){continue;}
        let d=textureLoad(buildings,q,i32(n),0);
        if h.state.y<0.5&&(d.a!=0u||(h.state.z<0.5&&d.b!=0u)){return true;}
    }
    return false;
}
@fragment fn particle_fragment(in:ParticleOut)->ScenePixel {
    if in.leaf==255u {discard;}
    var color=in.color;var alpha=in.opacity;var emission=in.emission;
    let size=in.footprint;
    var local=in.local;
    let core=all(local>=vec2<f32>(0))&&all(local<size);
    if !core {
        if in.leaf==21u {discard;}
        let t=clamp(dot(size*0.5-local,in.trail)/max(0.001,dot(in.trail,in.trail)),0.0,1.0);
        local+=in.trail*t;
        if any(local<vec2<f32>(0))||any(local>=size){discard;}
        alpha=(1.0-t)*0.7;if alpha<0.015{discard;}
        let world=vec2<i32>(floor(p.camera.xy)+floor(in.pos.xy));
        if terrain_material(world)!=0u{discard;}
    }
    if in.leaf>=9u {
        let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
        let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
        let world=vec2<i32>(floor(p.camera.xy)+floor((in.pos.xy-offset)/scale));
        if in.leaf==22u&&(terrain_material(world)!=0u||dynamic_cell(world)||facade_covers(world)){discard;}
        if in.leaf==12u&&(water_density(world)>0.04||terrain_material(world)==18u||terrain_material(world)==19u) {discard;}
        if in.leaf==9u&&water_density(world)<0.04 {discard;}
        if in.leaf==10u&&terrain_material(world)!=18u {discard;}
        if in.leaf==11u&&terrain_material(world)!=19u {discard;}
    }
    else if in.leaf>0u {
        let q=vec2<u32>(clamp(floor(local),vec2<f32>(0),vec2<f32>(2)));
        let masks=array<u32,8>(154u,178u,184u,58u,146u,273u,56u,84u);
        if (masks[(in.leaf-1u)%8u]&(1u<<(q.y*3u+q.x)))==0u {discard;}
        color*=select(0.8,1.2,q.y==0u);
    }
    if in.leaf==21u {
        let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
        let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
        let screen=floor((in.pos.xy-offset)/scale);let world=vec2<i32>(floor(p.camera.xy)+screen);
        if terrain_material(world)!=0u||dynamic_cell(world)||liquid(world)<0.2||facade_covers(world){discard;}
        if (screen.x>=8.0&&screen.x<90.0&&screen.y>=8.0&&screen.y<22.0)||(screen.x>=128.0&&screen.x<275.0&&screen.y>=281.0&&screen.y<298.0){discard;}
        let q=floor(local);let k=size.y-q.y;let root=vec2<f32>(world)-q+vec2<f32>(floor(ALGAE_WIDTH*0.5),size.y);
        let near=vec2<f32>((root.x-p.player.x)/12.0,(root.y-size.y*0.5-p.player.y-9.0)/24.0);
        let push=sign(near.x)*exp(-dot(near,near))*0.8;
        let phase=in.trail.x;let t=k/size.y;var plant=false;
        for(var stem=0;stem<3;stem++) {
            let fraction=1.0-f32(stem)*0.16;
            let bend=clamp(in.trail.y+push,-1.2,1.2)*t*t*3.5+sin(p.player.w*0.85+phase+k*0.19+f32(stem))*t*1.7;
            let center=floor(ALGAE_WIDTH*0.5)+bend+(f32(stem)-1.0)*t*1.2;
            if k<size.y*fraction&&(abs(q.x-center)<0.65||(i32(k)+stem*2+i32(phase*3.0))%6==0&&abs(q.x-center)<1.7){plant=true;}
        }
        if !plant {discard;}
        color*=mix(0.65,1.1,t);alpha=0.9;
    }
    if in.leaf>=15u&&in.leaf<=18u {
        let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
        let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
        let world=vec2<i32>(floor(p.camera.xy)+floor((in.pos.xy-offset)/scale));
        if terrain_material(world)!=0u||water_density(world)>0.15{discard;}
        let q=vec2<u32>(floor(local));let frame=(in.leaf-15u)%2u;
        let body=q.x==1u&&q.y>=1u;
        let wing=q.x!=1u&&q.y==frame;
        if !body&&!wing{discard;}
        if wing {color*=select(3.5,0.5,in.leaf>=17u);alpha*=0.4;emission=vec4<f32>(0,0,0,-1);}
        else if q.y==1u&&in.leaf>=17u {color*=0.22;emission=vec4<f32>(0,0,0,-1);}
    }
    if in.leaf==19u||in.leaf==20u {let world=vec2<i32>(floor(p.camera.xy)+floor(in.pos.xy));if terrain_material(world)!=0u||facade_covers(world){discard;}}
    if foreground_covers_except(in.pos.xy,in.owner){discard;}
    // Light surviving weather pixels, not all six quad vertices. Shared lamp()
    // includes the cave flashlight, colored sources, skylight and occlusion.
    if in.leaf>=12u&&in.leaf<=14u {
        let scale=max(1.0,floor(min(p.camera.z/400.0,p.camera.w/300.0)));
        let offset=floor((p.camera.zw-vec2<f32>(400,300)*scale)*0.5);
        let world=floor(p.camera.xy)+floor((in.pos.xy-offset)/scale);
        let water_tint=select(vec3<f32>(0.58,0.77,0.85),vec3<f32>(0.8,0.92,1.0),in.leaf==14u);
        color=display_to_linear(water_tint*lamp(world,false));
    }
    return ScenePixel(vec4<f32>(color,alpha),vec4<f32>(emission.rgb*alpha,emission.a));
}


@group(0) @binding(19) var<storage,read> water_impacts:array<vec4<f32>>;
@vertex fn splash_vertex(@builtin(vertex_index) vi:u32,@builtin(instance_index) ii:u32)->ParticleOut {
    let state=water_impacts[513u+ii*2u];
    let corners=array<vec2<f32>,6>(vec2<f32>(0,0),vec2<f32>(1,0),vec2<f32>(0,1),vec2<f32>(0,1),vec2<f32>(1,0),vec2<f32>(1,1));
    let size=vec2<f32>(state.w);let local=corners[vi]*size;
    let pixel=floor(state.xy)-floor(p.camera.xy)+local;
    var ndc=pixel/vec2<f32>(400,300)*2.0-1.0;
    if state.z<=0.0||any(pixel<vec2<f32>(-2))||any(pixel>vec2<f32>(402,302)){ndc=vec2<f32>(-4);}
    return ParticleOut(vec4<f32>(ndc*vec2<f32>(1,-1),0,1),vec3<f32>(0),corners[vi],14u,vec4<f32>(0,0,0,-1),local,vec2<f32>(0),smoothstep(0.0,0.15,state.z)*0.85,size,0.0);
}
