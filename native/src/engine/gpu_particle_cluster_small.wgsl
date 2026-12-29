// Bounded 2D inelastic contact projection. All outputs remain private until
// the complete component, trajectories and KKT/energy checks have passed.
@compute @workgroup_size(64)
fn ccd_clusters16(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 // Immutable certificates from preceding dispatches. parent_b is phase-local
 // chain scratch, reinitialized by pool_link before raster pointer jumping.
 if frame[id.x].small_island!=0u||frame[id.x].parent_b==ACCEPT{return;}
 let count=frame[id.x].ccd_count;if count==0u||count>=9u{return;}
 if count==1u {let peer=frame[id.x].ccd_peer;if frame[peer].ccd_count==1u{return;}}
 let ticket=frame[id.x].before.identity.y;
 for(var n=0u;n<count;n++){if frame[frame[id.x].neighbors[n]].before.identity.y<ticket{return;}}
 var ids:array<u32,16>;ids[0]=id.x;var size=1u;var cursor=0u;
 loop {
  if cursor>=size{break;}
  let node=ids[cursor];let degree=frame[node].ccd_count;
  if degree>=9u||!(ccd_dynamic(node)||ccd_held(node))||materials[frame[node].before.identity.x].contact.y!=0.0{return;}
  if raster_owner(endpoint(frame[node].before))!=frame[node].before.identity.y{return;}
  for(var n=0u;n<degree;n++){
   let peer=frame[node].neighbors[n];if peer>=p.info.x||frame[peer].before.identity.y==0u{return;}
   var present=false;for(var i=0u;i<size;i++){present=present||ids[i]==peer;}
   if !present{if size==16u{return;}ids[size]=peer;size+=1u;}
  }
  cursor+=1u;
 }
 if size<=4u{return;}
 for(var i=0u;i<size;i++){for(var j=i+1u;j<size;j++){
  if frame[ids[j]].before.identity.y<frame[ids[i]].before.identity.y{let tmp=ids[i];ids[i]=ids[j];ids[j]=tmp;}
 }}
 if ids[0]!=id.x{return;}
 var hits:array<SweepHit,120>;var first=2.0;var safe=1.0;var edge=0u;
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  let r=frame[ids[a]].before.motion.xy-frame[ids[b]].before.motion.xy;
  if all(abs(r)<vec2<f32>(0.9999)){return;}
  let hit=pair_sweep(ids[a],ids[b]);hits[edge]=hit;edge+=1u;
  if hit.axes!=0u {
   if hit.raw<first{let near=abs(hit.raw-first)<=1e-6;first=hit.raw;safe=select(hit.time,min(safe,hit.time),near);}
   else if abs(hit.raw-first)<=1e-6{safe=min(safe,hit.time);}
  }
 }}
 let time=select(1.0,safe,first<=1.0);var positions:array<vec2<f32>,16>;
 for(var i=0u;i<size;i++){
  positions[i]=mix(frame[ids[i]].before.motion.xy,frame[ids[i]].predicted.motion.xy,time);
  if !known(vec2<i32>(floor(positions[i]))){return;}
 }
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  if all(abs(positions[a]-positions[b])<vec2<f32>(0.9999))||all(vec2<i32>(floor(positions[a]))==vec2<i32>(floor(positions[b]))){return;}
 }}
 if first>1.0{for(var i=0u;i<size;i++){frame[ids[i]].ccd_island_size=size;frame[ids[i]].parent_a=ACCEPT;}return;}
 var at:array<vec2<f32>,16>;var original:array<vec2<f32>,16>;var velocity:array<vec2<f32>,16>;
 var inverse:array<f32,16>;var mass:array<f32,16>;var peak=1.0;var all_free=true;
 for(var i=0u;i<size;i++){
  at[i]=mix(frame[ids[i]].before.motion.xy,frame[ids[i]].predicted.motion.xy,first);
  let free=ccd_dynamic(ids[i]);all_free=all_free&&free;
  mass[i]=max(settling[frame[ids[i]].before.identity.x].mass,0.0001);inverse[i]=select(0.0,1.0/mass[i],free);
  original[i]=select(vec2<f32>(0),frame[ids[i]].predicted.motion.zw,free);velocity[i]=original[i];
  peak=max(peak,max(abs(original[i].x),abs(original[i].y)));
 }
 var contacts:array<u32,120>;var lambda:array<vec2<f32>,120>;var contact_count=0u;edge=0u;
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  let r=abs(at[a]-at[b]);var axes=0u;
  if abs(r.x-1.0)<=0.004&&r.y<=1.004{axes|=1u;}
  if abs(r.y-1.0)<=0.004&&r.x<=1.004{axes|=2u;}
  if hits[edge].axes!=0u&&abs(hits[edge].raw-first)<=1e-6{axes|=hits[edge].axes;}
  if axes!=0u&&inverse[a]+inverse[b]>0.0 {
   let signs=select(0u,1u,at[a].x>=at[b].x)|select(0u,2u,at[a].y>=at[b].y);
   contacts[contact_count]=a|(b<<4u)|(axes<<8u)|(signs<<10u);contact_count+=1u;
  }
  edge+=1u;
 }}
 let tolerance=0.0001+peak*0.00001;var converged=false;
 // Projected coordinate descent in nonnegative dual impulses. Each update is
 // an equal/opposite normal impulse, never independent position relaxation.
 for(var iteration=0u;iteration<64u;iteration++){
  for(var contact=0u;contact<contact_count;contact++){
   let code=contacts[contact];let a=code&15u;let b=(code>>4u)&15u;let denominator=inverse[a]+inverse[b];
   for(var axis=0u;axis<2u;axis++){if (code&(1u<<(8u+axis)))!=0u{
    let normal=select(-1.0,1.0,(code&(1u<<(10u+axis)))!=0u);
    let relative=(velocity[a][axis]-velocity[b][axis])*normal;
    let next=max(0.0,lambda[contact][axis]-relative/denominator);let change=next-lambda[contact][axis];
    lambda[contact][axis]=next;
    velocity[a][axis]+=normal*change*inverse[a];velocity[b][axis]-=normal*change*inverse[b];
   }}
  }
  // Check all compacted active contacts, preserving canonical pair order.
  // Noncontacts/held-held pairs cannot contribute to either residual or impulse.
  var residual=0.0;
  for(var contact=0u;contact<contact_count;contact++){
   let code=contacts[contact];let a=code&15u;let b=(code>>4u)&15u;let denominator=inverse[a]+inverse[b];
   for(var axis=0u;axis<2u;axis++){if (code&(1u<<(8u+axis)))!=0u{
    let normal=select(-1.0,1.0,(code&(1u<<(10u+axis)))!=0u);
    let relative=(velocity[a][axis]-velocity[b][axis])*normal;
    let next=max(0.0,lambda[contact][axis]-relative/denominator);
    residual=max(residual,max(max(0.0,-relative),abs(next-lambda[contact][axis])*max(inverse[a],inverse[b])));
   }}
  }
  if residual<=tolerance{converged=true;break;}
 }
 if !converged{return;}
 var energy_before=0.0;var energy_after=0.0;var momentum=vec2<f32>(0);var total_mass=0.0;
 for(var i=0u;i<size;i++){
  if !all(abs(velocity[i])<vec2<f32>(3.0e38)){return;}
  energy_before+=mass[i]*dot(original[i]/peak,original[i]/peak);
  energy_after+=mass[i]*dot(velocity[i]/peak,velocity[i]/peak);
  momentum+=mass[i]*(velocity[i]-original[i])/peak;total_mass+=mass[i];
 }
 if energy_after>energy_before+max(1.0,energy_before)*0.00002{return;}
 if all_free&&any(abs(momentum)>vec2<f32>(max(1.0,total_mass)*0.00002)){return;}
 // No partial writes on failed convergence, energy or trajectory validation.
 for(var i=0u;i<size;i++){
  let node=ids[i];frame[node].ccd_island_size=size;
  // Immutable to job discovery; pool_link later reinitializes this scratch.
  frame[node].parent_a=ACCEPT;
  if ccd_dynamic(node){frame[node].ccd_time=safe;frame[node].ccd_velocity=velocity[i];frame[node].ccd_enabled=1u;}
 }
}
