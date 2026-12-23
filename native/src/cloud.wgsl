// One continuous 3D noise sky volume. No cloud presets, cells or ellipsoids.
const CLOUD_PIXEL:f32=1.0;
fn cloud_hash3(p:vec3<i32>)->f32 {
    let h=rock_hash(p.xy^vec2<i32>(p.z*1597334677,p.z*381201581));
    return f32(h&65535u)/65535.0;
}
fn cloud_noise3(p:vec3<f32>)->f32 {
    let i=vec3<i32>(floor(p));let f=fract(p);let s=f*f*(3.0-2.0*f);
    let a=mix(cloud_hash3(i),cloud_hash3(i+vec3<i32>(1,0,0)),s.x);
    let b=mix(cloud_hash3(i+vec3<i32>(0,1,0)),cloud_hash3(i+vec3<i32>(1,1,0)),s.x);
    let c=mix(cloud_hash3(i+vec3<i32>(0,0,1)),cloud_hash3(i+vec3<i32>(1,0,1)),s.x);
    let d=mix(cloud_hash3(i+vec3<i32>(0,1,1)),cloud_hash3(i+vec3<i32>(1,1,1)),s.x);
    return mix(mix(a,b,s.y),mix(c,d,s.y),s.z);
}
fn cloud_fbm(p:vec3<f32>)->f32 {
    var q=p;var sum=0.0;var weight=0.57;
    for(var i=0;i<4;i++) {sum+=cloud_noise3(q)*weight;q=q*2.07+vec3<f32>(11.3,7.1,19.7);weight*=0.46;}
    return sum;
}
fn cloud_density(p:vec3<f32>)->f32 {
    if p.y< -0.15||p.y>1.7 {return 0.0;}
    let weather=stone_noise(p.xz*0.35+vec2<f32>(7,11));
    let base=stone_noise(p.xz*0.55)*0.12;
    let vertical=smoothstep(base,base+0.25,p.y)*(1.0-smoothstep(0.55,1.7,p.y));
    if vertical<0.01 {return 0.0;}
    let warp=vec3<f32>(cloud_noise3(p*0.38),cloud_noise3(p*0.38+vec3<f32>(3,7,11)),cloud_noise3(p*0.38+vec3<f32>(13,17,5)))-0.5;
    let billows=cloud_fbm(p*vec3<f32>(2.1,2.0,2.1)+warp*0.55);
    return max(0.0,billows-(0.60-weather*0.18))*vertical*5.0;
}
fn procedural_clouds(sky:vec2<f32>,seed:i32,seconds:f32,night:f32)->vec4<f32> {
    // Pixelise the sampling rays, not a collection of separate cloud sprites.
    let pixel=(floor(sky/CLOUD_PIXEL)+0.5)*CLOUD_PIXEL;
    let elevation=(145.0-pixel.y)/155.0;
    if elevation<=0.035 {return vec4<f32>(0);}
    let direction=normalize(vec3<f32>((pixel.x-200.0)/215.0,elevation,1.0));
    let s=u32(seed);let salt=vec3<f32>(f32(s%251u),f32((s>>8u)%97u),f32((s>>16u)%241u))*3.17;
    let origin=vec3<f32>(salt.x+seconds*0.018,-1.2,salt.z+seconds*0.006);
    let enter=1.05/direction.y;let leave=min(18.0,2.9/direction.y);
    if enter>=leave {return vec4<f32>(0);}
    let step=(leave-enter)/32.0;
    var optical=0.0;var hit=vec3<f32>(0);var hit_density=0.0;var found=false;
    let phase=0.5+stone_noise(pixel*0.17+salt.xz)*0.24;
    for(var i=0;i<32;i++) {
        let p=origin+direction*(enter+(f32(i)+phase)*step);
        let density=cloud_density(p);
        optical+=density*step;
        if optical>0.08&&!found {hit=p;hit_density=density;found=true;}
        if optical>2.1 {break;}
    }
    if optical*smoothstep(0.035,0.16,elevation)<0.17||!found {return vec4<f32>(0);}
    // Sample broad optical depth toward the sun; retain one shadow color.
    let light=normalize(vec3<f32>(-0.45,0.84,-0.3));
    var occlusion=0.0;
    for(var i=0;i<4;i++) {occlusion+=cloud_density(hit+light*(0.18+f32(i)*0.3))*0.3;}
    let normal=normalize(vec3<f32>(hit_density-cloud_density(hit+vec3<f32>(0.09,0,0)),
        hit_density-cloud_density(hit+vec3<f32>(0,0.09,0)),
        hit_density-cloud_density(hit+vec3<f32>(0,0,0.09)))+vec3<f32>(0.0001));
    let diffuse=max(0.0,dot(normal,light));
    let shadow=((1.0-diffuse)*0.26+occlusion*0.72+min(optical,2.0)*0.24)*smoothstep(0.15,0.55,optical);
    let band=select(select(2u,1u,shadow>0.20),0u,shadow>0.48);
    let colors=array<vec3<f32>,3>(vec3<f32>(153,193,199),vec3<f32>(232,236,216),vec3<f32>(247,243,220));
    let color=mix(colors[band]/255.0,colors[band]/255.0*vec3<f32>(0.25,0.34,0.41),night);
    return vec4<f32>(color,1.0);
}
