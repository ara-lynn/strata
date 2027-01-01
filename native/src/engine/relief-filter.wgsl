@group(0) @binding(0) var input_height:texture_2d<f32>;
@group(0) @binding(1) var output_height:texture_storage_2d<r32float,write>;
@group(0) @binding(2) var<uniform> axis:vec4<i32>;
@compute @workgroup_size(8,8)
fn smooth_height(@builtin(global_invocation_id) id:vec3<u32>) {
    let q=vec2<i32>(id.xy);if any(q>=axis.zw){return;}
    let h=textureLoad(input_height,q,0).r;
    if h< -1e10 {textureStore(output_height,q,vec4<f32>(h));return;}
    let weights=array<f32,5>(70.0,56.0,28.0,8.0,1.0);
    var sum=h*70.0;var total=70.0;
    for(var sign= -1;sign<=1;sign+=2) {
        for(var step=1;step<=4;step++) {
            let at=q+axis.xy*(step*sign);
            if any(at<vec2<i32>(0))||any(at>=axis.zw){break;}
            let v=textureLoad(input_height,at,0).r;
            // Stop at the first opening: a wall behind that hole cannot bleed in.
            if v< -1e10 {break;}
            sum+=v*weights[step];total+=weights[step];
        }
    }
    textureStore(output_height,q,vec4<f32>(sum/total));
}
