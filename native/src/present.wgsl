@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(2) var glow:texture_2d<f32>;
struct Presentation {size:vec4<f32>,viewport:vec4<f32>};
struct Wave {position:vec4<f32>,shape:vec4<f32>};
struct Post {info:vec4<f32>,aim:vec4<f32>,waves:array<Wave,8>};
@group(0) @binding(3) var<uniform> post:Post;
fn protected_hud(q:vec2<i32>)->bool {
    if post.info.z<0.5{return false;}
    if q.x>=128&&q.x<275&&q.y>=281&&q.y<298{return true;}
    if q.x>=8&&q.x<90&&q.y>=8&&q.y<21{return true;}
    let d=abs(vec2<f32>(q)-floor(post.aim.xy));
    return (d.x==0.0&&d.y>=2.0&&d.y<=4.0)||(d.y==0.0&&d.x>=2.0&&d.x<=4.0);
}
@group(0) @binding(1) var<uniform> p:Presentation;
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4<f32> {
    let uv=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));
    return vec4<f32>(uv*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1);
}
@fragment fn fragment(@builtin(position) pos:vec4<f32>)->@location(0) vec4<f32> {
    let scale=max(1.0,floor(min(p.viewport.z/400.0,p.viewport.w/300.0)));
    let offset=p.viewport.xy+floor((p.viewport.zw-vec2<f32>(400,300)*scale)*0.5);
    let pixel=vec2<i32>(floor((pos.xy-offset)/scale));
    if any(pixel<vec2<i32>(0))||any(pixel>=vec2<i32>(400,300)){return vec4<f32>(0.001,0.002,0.003,1);}
    var sample_pixel=pixel;
    if post.info.x>0.0&&!protected_hud(pixel) {
        var warp=vec2<f32>(0);
        for(var n=0u;n<u32(post.info.x);n++) {
            let w=post.waves[n];let delta=vec2<f32>(pixel)+vec2<f32>(0.5)-w.position.xy;
            let distance=length(delta);let q=(distance-w.position.z)/w.shape.x;
            if abs(q)<3.0&&distance>0.01 {
                warp+=delta/distance*q*exp(-q*q*0.5)*w.position.w;
            }
        }
        let candidate=clamp(pixel+vec2<i32>(round(clamp(warp,vec2<f32>(-6),vec2<f32>(6)))),vec2<i32>(0),vec2<i32>(399,299));
        if !protected_hud(candidate){sample_pixel=candidate;}
    }
    let base=textureLoad(scene,sample_pixel,0);
    if p.size.z<0.5{return base;}
    let halo=textureLoad(glow,sample_pixel,0).rgb;
    return vec4<f32>(base.rgb+halo*0.9,base.a);
}
