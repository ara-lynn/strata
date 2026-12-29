// Prescribed translating boxes. Finite-mass reactions and mixed contact graphs
// remain with the caller. A certified isolated hit is handed back once, with
// its original ticket and the full remaining-time boundary-frame response.
struct Translation {start:vec4<f32>,end:vec4<f32>};
struct BoundaryResult {particle:Particle,impact:vec2<f32>,handled:u32};
fn translating_contact(input:Particle)->BoundaryResult {
 var result=BoundaryResult(input,input.motion.xy,0u);
 if commands.air.w==0.0||(input.identity.z&131072u)!=0u{return result;}
 let dt=1.0/60.0;let velocity=flight_velocity(input);
 let movement=velocity*dt;var first=2.0;var chosen=32u;var normal=vec2<f32>(0);
 for(var i=0u;i<u32(commands.air.w);i++){
  let b=commands.boxes[i];let half=b.start.zw+0.501;
  let low=min(b.start.xy,b.end.xy)-half;let high=max(b.start.xy,b.end.xy)+half;
  if any(max(input.motion.xy,input.motion.xy+movement)<low)||any(min(input.motion.xy,input.motion.xy+movement)>high){continue;}
  let r=input.motion.xy-b.start.xy;let d=movement-(b.end.xy-b.start.xy);
  if all(abs(r)<=half){continue;} // Initial packing is not a swept contact.
  var enter=-1e30;var leave=1e30;var n=vec2<f32>(0);var possible=true;
  for(var axis=0u;axis<2u;axis++){
   if abs(d[axis])<1e-12 {possible=possible&&abs(r[axis])<=half[axis];}
   else {
    let t0=(-half[axis]-r[axis])/d[axis];let t1=(half[axis]-r[axis])/d[axis];
    let near=min(t0,t1);leave=min(leave,max(t0,t1));
    if near>enter {enter=near;n=vec2<f32>(0);n[axis]=-sign(d[axis]);}
   }
  }
  if possible&&enter>=0.0&&enter<=1.0&&enter<=leave&&enter<first {
   first=enter;chosen=i;normal=n;
  }
 }
 if chosen==32u{return result;}
 let b=commands.boxes[chosen];let box=vec4<f32>(b.end.xy-b.start.zw-0.001,b.end.xy+b.start.zw+0.001);
 let impact=input.motion.xy+movement*first;
 // World is authoritative; filter only the selected isolated body's mask.
 if trace_filtered(input.motion.xy,impact,commands.counts.z,box).flags!=0u{return result;}
 var relative=velocity-b.end.zw;let closing=dot(relative,normal);
 if closing>=0.0{return result;}
 relative-=normal*(1.0+materials[input.identity.x].contact.y)*closing;
 let after=relative+b.end.zw;
 let skin=max(0.003,max(abs(impact.x),abs(impact.y))*0.00000023841858);
 let end=impact+normal*skin+after*(dt*(1.0-first));
 // Body isolation certifies this corridor only. A long incoming/outgoing
 // tangent could otherwise cross another moving obstacle between snapshots.
 let corridor_low=min(b.start.xy,b.end.xy)-b.start.zw-1.0;
 let corridor_high=max(b.start.xy,b.end.xy)+b.start.zw+1.0;
 if any(min(input.motion.xy,min(impact,end))<corridor_low)||any(max(input.motion.xy,max(impact,end))>corridor_high){return result;}
 if trace_filtered(impact+normal*skin,end,commands.counts.z,box).flags!=0u{return result;}
 if !known(vec2<i32>(floor(end)))||cell(vec2<i32>(floor(end)))!=0u{return result;}
 result.particle.motion=vec4<f32>(end,after);result.particle.identity.z=4u;
 result.impact=impact;result.handled=1u;return result;
}
