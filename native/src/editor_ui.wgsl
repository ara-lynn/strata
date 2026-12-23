struct Params {size:vec4<f32>};
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var font:texture_2d<f32>;
@group(0) @binding(2) var font_sampler:sampler;
@group(0) @binding(3) var preview:texture_2d<f32>;
@group(0) @binding(4) var pixel_sampler:sampler;
struct Out {@builtin(position) pos:vec4<f32>,@location(0) uv:vec2<f32>,@location(1) local:vec2<f32>,@location(2) @interpolate(flat) rect:vec4<f32>,@location(3) @interpolate(flat) color:vec4<f32>,@location(4) @interpolate(flat) options:vec4<f32>};
@vertex fn vertex(@builtin(vertex_index) index:u32,@location(0) rect:vec4<f32>,@location(1) color:vec4<f32>,@location(2) uv:vec4<f32>,@location(3) options:vec4<f32>)->Out {
    let corners=array<vec2<f32>,6>(vec2<f32>(0,0),vec2<f32>(1,0),vec2<f32>(0,1),vec2<f32>(0,1),vec2<f32>(1,0),vec2<f32>(1,1));
    let q=corners[index];let xy=rect.xy+q*rect.zw;
    return Out(vec4<f32>(xy/p.size.xy*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1),mix(uv.xy,uv.zw,q),q,rect,color,options);
}
fn linear(c:vec3<f32>)->vec3<f32>{return select(c/12.92,pow((c+0.055)/1.055,vec3<f32>(2.4)),c>vec3<f32>(0.04045));}
@fragment fn fragment(in:Out)->@location(0) vec4<f32> {
    var color=in.color;var alpha=1.0;
    if in.options.y<0.5 {
        let half=in.rect.zw*0.5;let radius=min(in.options.x,min(half.x,half.y));
        let d=abs((in.local-0.5)*in.rect.zw)-half+radius;
        let distance=length(max(d,vec2<f32>(0)))+min(max(d.x,d.y),0.0)-radius;
        alpha=1.0-smoothstep(-0.7,0.7,distance);
        if in.options.z>0.0 {alpha*=smoothstep(-in.options.z-0.7,-in.options.z+0.7,distance);}
    } else if in.options.y<1.5 {alpha=textureSampleLevel(font,font_sampler,in.uv,0.0).r;}
    else {let sample=textureSampleLevel(preview,pixel_sampler,in.uv,0.0);color*=sample;}
    return vec4<f32>(linear(color.rgb),color.a*alpha);
}
