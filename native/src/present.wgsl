@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(2) var glow:texture_2d<f32>;
struct Presentation {size:vec4<f32>,viewport:vec4<f32>};
struct Wave {position:vec4<f32>,shape:vec4<f32>};
struct Wake {position:vec4<f32>,flow:vec4<f32>,shape:vec4<f32>};
struct Post {info:vec4<f32>,aim:vec4<f32>,waves:array<Wave,8>,wakes:array<Wake,8>};
@group(0) @binding(3) var<uniform> post:Post;
fn protected_hud(q:vec2<i32>)->bool {
    if post.info.z<0.5{return false;}
    if q.x>=128&&q.x<275&&q.y>=281&&q.y<298{return true;}
    if q.x>=8&&q.x<90&&q.y>=8&&q.y<21{return true;}
    let d=abs(vec2<f32>(q)-floor(post.aim.xy));
    return (d.x==0.0&&d.y>=2.0&&d.y<=4.0)||(d.y==0.0&&d.x>=2.0&&d.x<=4.0);
}
fn air_core(pixel:vec2<f32>)->bool {
    for(var n=0u;n<u32(post.info.y);n++) {
        let w=post.wakes[n];let d=pixel-w.position.xy;
        let q=vec2<f32>(dot(d,w.shape.zw),dot(d,vec2<f32>(-w.shape.w,w.shape.z)));
        if all(abs(q)<=w.shape.xy){return true;}
    }
    return false;
}
fn air_warp(pixel:vec2<f32>)->vec2<f32> {
    if air_core(pixel){return vec2<f32>(0);}
    var result=vec2<f32>(0);
    for(var n=0u;n<u32(post.info.y);n++) {
        let w=post.wakes[n];let dir=w.flow.xy;let side=vec2<f32>(-dir.y,dir.x);
        let d=pixel-w.position.xy;let along=dot(d,dir);let across=dot(d,side);
        let r=w.position.z;let len=max(1.0,w.position.w);
        let axial=abs(dot(dir,w.shape.zw))*w.shape.x+abs(dot(dir,vec2<f32>(-w.shape.w,w.shape.z)))*w.shape.y;
        if along< -axial-len-r||along>axial+r*1.7||abs(across)>r*2.0 {continue;}
        let front=(along-axial-r*0.45)/(r*0.45);
        let bow=exp(-front*front-across*across/(r*r));
        let t=clamp((-along-axial)/len,0.0,1.0);let width=r*(0.4+t*0.7);
        let envelope=smoothstep(0.0,0.14,t)*(1.0-smoothstep(0.35,1.0,t))*exp(-across*across/(width*width));
        let phase=along*0.22+post.aim.z*18.0+w.flow.w;
        let curl=side*(sin(phase)*0.7+across/r*0.35)+dir*cos(phase*0.73)*0.22;
        result+=(dir*bow+curl*envelope)*w.flow.z;
    }
    return result;
}
@group(0) @binding(1) var<uniform> p:Presentation;
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4<f32> {
    let uv=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));
    return vec4<f32>(uv*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1);
}
@fragment fn fragment(@builtin(position) pos:vec4<f32>)->@location(0) vec4<f32> {
    let scale=select(max(1.0,floor(min(p.viewport.z/400.0,p.viewport.w/300.0))),max(0.01,p.size.w),p.size.w>0.0);
    let offset=p.viewport.xy+floor((p.viewport.zw-vec2<f32>(400,300)*scale)*0.5);
    let pixel=vec2<i32>(floor((pos.xy-offset)/scale));
    if any(pixel<vec2<i32>(0))||any(pixel>=vec2<i32>(400,300)){return vec4<f32>(0.001,0.002,0.003,1);}
    var sample_pixel=pixel;
    if (post.info.x>0.0||post.info.y>0.0)&&!protected_hud(pixel) {
        var warp=vec2<f32>(0);
        for(var n=0u;n<u32(post.info.x);n++) {
            let w=post.waves[n];let delta=vec2<f32>(pixel)+vec2<f32>(0.5)-w.position.xy;
            let distance=length(delta);let q=(distance-w.position.z)/w.shape.x;
            if abs(q)<3.0&&distance>0.01 {
                warp+=delta/distance*q*exp(-q*q*0.5)*w.position.w;
            }
        }
        if post.info.y>0.0{warp+=air_warp(vec2<f32>(pixel)+vec2<f32>(0.5));}
        let candidate=clamp(pixel+vec2<i32>(round(clamp(warp,vec2<f32>(-6),vec2<f32>(6)))),vec2<i32>(0),vec2<i32>(399,299));
        if !protected_hud(candidate)&&!(post.info.y>0.0&&air_core(vec2<f32>(candidate)+vec2<f32>(0.5))&&!air_core(vec2<f32>(pixel)+vec2<f32>(0.5))){sample_pixel=candidate;}
    }
    let base=textureLoad(scene,sample_pixel,0);
    if p.size.z<0.5{return base;}
    let halo=textureLoad(glow,sample_pixel,0).rgb;
    return vec4<f32>(base.rgb+halo*0.9,base.a);
}
