// Unclamped acceleration/magnetic bases. Apply material coupling before clamping.
struct Kernel {position:vec4<f32>,data:vec4<f32>};
struct Params {window:vec4<i32>,bins:vec4<i32>};
@group(0) @binding(0) var<storage,read> table:array<Kernel>;
@group(0) @binding(1) var field:texture_storage_2d<rgba32float,write>;
@group(0) @binding(2) var<uniform> p:Params;
@compute @workgroup_size(8,8)
fn bake(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id.xy>=vec2<u32>(p.bins.zw)){return;}
    let world=p.window.xy+p.window.zw+vec2<i32>(id.xy);
    let bin=vec2<i32>(floor(vec2<f32>(world)/128.0))-p.bins.xy;
    let head=table[128u+u32(bin.y*5+bin.x)].position.xy;
    var value=vec4<f32>(0);
    for(var n=0u;n<u32(head.y);n++){
        let ri=u32(head.x)+n;let packed=table[153u+ri/8u];let c=ri%8u;
        var index=0u;if c<4u{index=u32(packed.position[c]);}else{index=u32(packed.data[c-4u]);}
        let k=table[index];let d=k.position.xy-vec2<f32>(world)-vec2<f32>(0.5);
        let r2=dot(d,d);let edge=1.0-r2/k.position.z;
        if edge>0.0 {
            let a=d*(k.data.x*edge*edge/max(sqrt(r2),k.position.w));
            if k.data.y==0.0 {value+=vec4<f32>(a,0,0);}else{value+=vec4<f32>(0,0,a);}
        }
    }
    textureStore(field,world&vec2<i32>(511),value);
}
