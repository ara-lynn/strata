// Extends gpu_particles.wgsl. Tickets and response coefficients are caller data.
struct Events {count:atomic<u32>,a:u32,b:u32,c:u32,values:array<Particle>};
struct Commands {counts:vec4<u32>,air:vec4<f32>,impulses:array<vec4<f32>,256>,boxes:array<Translation,32>,wake:AirWind,wake_drag:array<vec4<f32>,64>};
@group(0) @binding(4) var<storage,read_write> events:Events;
@group(0) @binding(5) var<uniform> commands:Commands;
@compute @workgroup_size(64)
fn pool_step(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}
 var a=frame[id.x].before;if a.identity.y==0u{return;}
 if (a.identity.z&65536u)!=0u {return;}
 if known(endpoint(a))&&raster_owner(endpoint(a))!=a.identity.y {a.identity.z=2u;frame[id.x].predicted=a;return;}
 if (a.identity.z&131072u)==0u {
   for(var n=0u;n<commands.counts.y;n++){
    let s=commands.impulses[n];let delta=a.motion.xy-s.xy;let d=max(length(delta),1.0);
    if d<s.z {let impulse=delta/d*(1.0-d/s.z)*s.w*materials[a.identity.x].contact.w;a.motion.z+=impulse.x;a.motion.w+=impulse.y;}
   }
  }
 if commands.counts.x==0u&&max(abs(a.motion.z),abs(a.motion.w))<=10000.0 {
  // Integrator damps horizontal velocity; add the matching constant-air term.
  a.motion.z+=commands.air.x*(exp(materials[a.identity.x].contact.x/60.0)-1.0);
  if commands.wake.info.x>0.0 {
   var sum=vec3<f32>(0);
   for(var n=0u;n<u32(commands.wake.info.x);n++){sum+=air_weighted_kernel(commands.wake.kernels[n],a.motion.xy);}
   let f=air_normalize(sum);
   let rate=commands.wake_drag[a.identity.x/4u][a.identity.x%4u]/60.0;
   let t=rate*f.z;let blend=t/(1.0+t);
   let delta=(f.xy-a.motion.zw)*blend;
   a.motion.z+=delta.x;a.motion.w+=delta.y;
  }
  let boundary=translating_contact(a);
  if boundary.handled!=0u {
   a=boundary.particle;frame[id.x].reserved=2u;
   frame[id.x].bounds=vec4<f32>(min(frame[id.x].before.motion.xy,min(boundary.impact,a.motion.xy))-0.5,max(frame[id.x].before.motion.xy,max(boundary.impact,a.motion.xy))+0.5);
  }else{a=integrate(a);frame[id.x].reserved=select(0u,1u,(a.identity.z&3u)!=0u);}
 }else{a.identity.z=4u;}
 if a.identity.z==1u {a=static_settle(a);}
 frame[id.x].predicted=a;
}
@compute @workgroup_size(64)
fn settle_resolve(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}
 var a=exclude_commit(id.x);if a.identity.y==0u||(a.identity.z&65536u)!=0u{return;}
 // A curved boundary trajectory cannot enter the linear grain graph. Only an
 // empty swept neighbourhood can accept it. Mixed contacts use the old handoff.
 if frame[id.x].reserved==2u&&frame[id.x].ccd_count!=0u {a=frame[id.x].before;a.identity.z=4u;}
 if (a.identity.z&15u)!=0u {
  let at=atomicAdd(&events.count,1u);
  // Capacity equals the slot pool: at most one event per live slot per tick.
  if at<arrayLength(&events.values){a.identity.z|=65536u;events.values[at]=a;}
 }
 particles[id.x]=a;
}
