// World-aligned parallax sky, procedural cloud volumes, sun and detailed moon.
// Stable world-space tree cells: three neighbours cover jittered, overlapping
// crowns. There is no screen/chunk seed, so the forest never snaps on streaming.
fn forest_silhouette(q:vec2<f32>,layer:u32,seed:i32)->bool {
    let spacing=12.0+f32(layer)*5.0;
    let baseline=132.0+f32(layer)*25.0;
    if q.y>baseline+22.0{return true;}
    let cell=i32(floor(q.x/spacing));
    for(var neighbour=-1;neighbour<=1;neighbour++) {
        let index=cell+neighbour;
        let h=rock_hash(vec2<i32>(index,seed+i32(layer)*713));
        let cx=(f32(index)+0.5)*spacing+(f32(h&255u)/255.0-0.5)*spacing*0.7;
        let root=baseline+stone_noise(vec2<f32>(cx*0.009,17.0+f32(layer)*9.0))*18.0;
        if q.y>=root{return true;}
        let height=26.0+f32(layer)*7.0+f32((h>>8u)&255u)/255.0*(40.0+f32(layer)*9.0);
        let y=q.y-(root-height);
        if y<0.0||y>height{continue;}
        let lean=(f32((h>>24u)&31u)/31.0-0.5)*height*0.055;
        let dx=q.x-cx-lean*(1.0-y/height);
        if abs(dx)<0.55+f32(layer)*0.12{return true;}
        let t=y/height;
        let tier=y/(4.0+f32(h%4u)+f32(layer));
        let branch=rock_hash(vec2<i32>(index*31+i32(floor(tier)),seed+i32(layer)));
        let side=select(f32(branch&31u),f32((branch>>8u)&31u),dx>0.0)/31.0;
        let width=(2.0+height*(0.16+f32((h>>20u)&15u)/15.0*0.055))*pow(t,0.9);
        // Downward spreading boughs, broken tips, narrow tops, broad lower tiers.
        let bough=(0.53+fract(tier)*0.47)*(0.84+side*0.23);
        let needle=select(0.0,0.7,(i32(floor(y))+index)%3==0);
        if t<0.95&&abs(dx)<width*bough-needle{return true;}
    }
    return false;
}
fn moon_color(q:vec2<f32>)->vec3<f32> {
    let n=q/19.0;let d=dot(n,n);let z=sqrt(max(0.0,1.0-d));
    let lighting=max(0.0,n.x*0.14-n.y*0.2+z*0.96);
    var shade=0.56+lighting*0.29+stone_noise(q*0.22)*0.10
        +(f32(rock_hash(vec2<i32>(q)+vec2<i32>(19))%7u)-3.0)*0.008;
    var random=u32(surface.origin.z)+311u;
    for(var i=0;i<15;i++) {
        random=random*1664525u+1013904223u;let x=(f32(random)/4294967296.0-0.5)*19.0*1.65;
        random=random*1664525u+1013904223u;let y=(f32(random)/4294967296.0-0.5)*19.0*1.65;
        random=random*1664525u+1013904223u;let radius=1.1+f32(random)/4294967296.0*2.7;
        let delta=q-vec2<f32>(x,y);let t=length(delta)/radius;
        if t<0.72 {shade-=0.16*(1.0-t*0.4);} else if t<1.12 {shade+=select(-0.07,0.11,delta.x-delta.y>0.0);}
    }
    if d>0.94 {shade-=0.07;}
    let colors=array<vec3<f32>,7>(vec3<f32>(119,139,130),vec3<f32>(141,159,142),vec3<f32>(164,180,156),
        vec3<f32>(188,200,172),vec3<f32>(209,216,183),vec3<f32>(226,229,196),vec3<f32>(237,240,211));
    return colors[u32(clamp(round(shade*6.0),0.0,6.0))]/255.0;
}
fn sky_color(screen:vec2<f32>)->vec3<f32> {
    let camera=p.camera.xy-vec2<f32>(0,1024);
    let q=screen+floor(camera*vec2<f32>(0.1,0.08));
    let t=clamp(q.y/330.0,0.0,1.0);
    let a=mix(vec3<f32>(119,179,207),vec3<f32>(16,36,49),p.player.z)/255.0;
    let b=mix(vec3<f32>(179,213,213),vec3<f32>(35,60,70),p.player.z)/255.0;
    let c=mix(vec3<f32>(225,223,183),vec3<f32>(75,90,80),p.player.z)/255.0;
    let d=mix(vec3<f32>(150,184,162),vec3<f32>(23,46,53),p.player.z)/255.0;
    var color=mix(a,b,clamp(t/0.4,0.0,1.0));
    if t>0.4 {color=mix(b,c,clamp((t-0.4)/0.35,0.0,1.0));}
    if t>0.75 {color=mix(c,d,(t-0.75)/0.25);}
    let point=vec2<i32>(q);let star=rock_hash(point^vec2<i32>(surface.origin.z));
    if p.player.z>0.5&&q.y<180.0&&star>4291101825u {color=mix(color,vec3<f32>(0.82,0.86,0.78),select(0.28,0.65,star%7u==0u));}
    let celestial=q-vec2<f32>(294,41);let r=length(celestial);
    if p.player.z>0.5 {if r<=19.0 {color=moon_color(celestial);}}
    else {
        if r<=18.0 {color=select(select(vec3<f32>(1,0.94,0.72),vec3<f32>(0.96,0.85,0.55),r>12.5),mix(color,vec3<f32>(1,0.94,0.70),0.15),r>14.0);}
    }
    let cloud=procedural_clouds(q,surface.origin.z,p.player.w,p.player.z);
    // Clouds are in front of both celestial bodies.
    if cloud.a>0.0 {color=cloud.rgb;}
    let fog=p.fog_forest.rgb;
    let night=mix(1.0,0.25,p.player.z);
    for(var layer=0u;layer<3u;layer++) {
        let speed=array<vec2<f32>,3>(vec2<f32>(0.22,0.14),vec2<f32>(0.36,0.23),vec2<f32>(0.55,0.35));
        let forest=screen+floor(camera*speed[layer]);
        if forest_silhouette(forest,layer,surface.origin.z) {
            let shades=array<vec3<f32>,3>(fog*0.92+vec3<f32>(0.045,0.055,0.055),fog*vec3<f32>(0.69,0.76,0.79),fog*vec3<f32>(0.43,0.57,0.62));
            color=shades[layer]*night;
        }
    }
    return color;
}
