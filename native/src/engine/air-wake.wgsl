// Numerical counterpart of engine::air_wake. Callers read individual uniform
// kernels: do not copy the 400-byte Wind into each shader invocation's locals.
struct AirKernel {position:vec4<f32>,velocity:vec4<f32>,shape:vec4<f32>};
struct AirWind {info:vec4<f32>,kernels:array<AirKernel,8>};
fn air_weighted_kernel(k:AirKernel,point:vec2<f32>)->vec3<f32>{
 let d=point-k.position.xy;let u=k.velocity.xy;
 let along=dot(d,u);let side=dot(d,vec2<f32>(-u.y,u.x));
 let axial=along-clamp(along,-k.position.w,k.shape.x);
 let edge=1.0-(axial*axial+side*side)*k.position.z;
 if edge<=0.0{return vec3<f32>(0);}
 let taper=clamp(1.0+min(along,0.0)/(k.position.w+1.0),0.0,1.0);
 let speed=k.velocity.z*(0.35+0.65*taper);
 let cross=k.velocity.w*edge-side*sqrt(k.position.z)*speed*0.35;
 let velocity=u*speed+vec2<f32>(-u.y,u.x)*cross;
 let w=edge*edge;return vec3<f32>(velocity*w,w);
}
fn air_normalize(sum:vec3<f32>)->vec3<f32>{
 if sum.z<=0.0{return vec3<f32>(0);}
 return vec3<f32>(sum.xy/sum.z,min(1.0,sum.z));
}
