struct Screen { size:vec2<f32>, srgb:f32, pad:f32 };
@group(0) @binding(0) var<uniform> screen:Screen;
@group(1) @binding(0) var image:texture_2d<f32>;
@group(1) @binding(1) var image_sampler:sampler;
struct Vertex { @builtin(position) position:vec4<f32>, @location(0) uv:vec2<f32>, @location(1) color:vec4<f32> };
@vertex fn vertex(@location(0) position:vec2<f32>, @location(1) uv:vec2<f32>, @location(2) color:vec4<f32>)->Vertex {
    return Vertex(vec4<f32>(position/screen.size*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1),uv,color);
}
fn linear(c:vec3<f32>)->vec3<f32> {
    return select(c/12.92,pow((c+vec3<f32>(0.055))/1.055,vec3<f32>(2.4)),c>vec3<f32>(0.04045));
}
@fragment fn fragment(v:Vertex)->@location(0) vec4<f32> {
    let color=v.color*textureSample(image,image_sampler,v.uv);
    return vec4<f32>(select(color.rgb,linear(color.rgb),screen.srgb>0.5),color.a);
}
