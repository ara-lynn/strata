@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var<uniform> direction:vec4<i32>;
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4<f32>{
 let uv=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));return vec4<f32>(uv*vec2<f32>(2,-2)+vec2<f32>(-1,1),0,1);
}
// Alpha: -1 opaque surface, 0 empty, >0 emitter/transport radius in world pixels.
// Search stops at opaque texels, so a thin wall cannot be skipped by a wide kernel.
@fragment fn fragment(@builtin(position) p:vec4<f32>)->@location(0) vec4<f32>{
 let xy=vec2<i32>(p.xy);let center=textureLoad(source,xy,0);
 if center.a<0.0{return vec4<f32>(0,0,0,-1);}
 var sum=vec3<f32>(0);var radius=0.0;
 if center.a>0.0 {let sigma=max(0.65,center.a/2.5);sum=center.rgb/(2.506628*sigma);radius=center.a;}
 for(var sign=-1;sign<=1;sign+=2){
  for(var d=1;d<=16;d++){
   let q=xy+direction.xy*d*sign;if any(q<vec2<i32>(0))||any(q>=direction.zw){break;}
   let v=textureLoad(source,q,0);if v.a<0.0{break;}
   if v.a>0.0&&f32(d)<=v.a {
    let sigma=max(0.65,v.a/2.5);let w=exp(-f32(d*d)/(2.0*sigma*sigma))/(2.506628*sigma);
    sum+=v.rgb*w;radius=max(radius,v.a);
   }
  }
 }
 return vec4<f32>(sum,radius);
}
