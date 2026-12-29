// Exact bounded isotonic projection for closed collinear inert components.
// Neighbour lists remain bounded: any overflow rejects the whole component.
@compute @workgroup_size(64)
fn ccd_chains(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 // Written by the previous island dispatch, immutable throughout this pass.
 // Do not read ccd_island_size here: this pass itself writes that field.
 if frame[id.x].small_island!=0u{return;}
 let count=frame[id.x].ccd_count;if count==0u||count>=4u{return;}
 if count==1u {let peer=frame[id.x].ccd_peer;if frame[peer].ccd_count==1u{return;}}
 let ticket=frame[id.x].before.identity.y;
 for(var n=0u;n<count;n++){if frame[frame[id.x].neighbors[n]].before.identity.y<ticket{return;}}
 var ids:array<u32,32>;ids[0]=id.x;var size=1u;var cursor=0u;
 loop {
  if cursor>=size{break;}
  let node=ids[cursor];let degree=frame[node].ccd_count;
  if degree>=4u||!(ccd_dynamic(node)||ccd_held(node))||materials[frame[node].before.identity.x].contact.y!=0.0{return;}
  if raster_owner(endpoint(frame[node].before))!=frame[node].before.identity.y{return;}
  for(var n=0u;n<degree;n++){
   let peer=frame[node].neighbors[n];if peer>=p.info.x||frame[peer].before.identity.y==0u{return;}
   var present=false;for(var i=0u;i<size;i++){present=present||ids[i]==peer;}
   if !present{if size==32u{return;}ids[size]=peer;size+=1u;}
  }
  cursor+=1u;
 }
 if size<=4u{return;}
 var same_x=true;var same_y=true;let origin=frame[ids[0]].before.motion.xy;
 for(var i=0u;i<size;i++){
  if frame[ids[i]].before.identity.y<ticket{return;}
  same_x=same_x&&frame[ids[i]].before.motion.x==origin.x;
  same_y=same_y&&frame[ids[i]].before.motion.y==origin.y;
 }
 if !same_x&&!same_y{return;}
 let axis=select(1u,0u,same_y);let transverse=1u-axis;
 let shift=frame[ids[0]].predicted.motion[transverse]-frame[ids[0]].before.motion[transverse];
 for(var i=0u;i<size;i++){
  if frame[ids[i]].predicted.motion[transverse]-frame[ids[i]].before.motion[transverse]!=shift{return;}
 }
 // Sort by geometric order; one dimensional trajectories can first collide
 // only with an adjacent neighbour. No all-pairs TOI or Bell enumeration.
 for(var i=1u;i<size;i++){
  let node=ids[i];let x=frame[node].before.motion[axis];var j=i;
  while j>0u {if frame[ids[j-1u]].before.motion[axis]<=x{break;}ids[j]=ids[j-1u];j-=1u;}
  ids[j]=node;
 }
 var hits:array<SweepHit,31>;var first=2.0;var safe=1.0;
 for(var i=1u;i<size;i++){
  if frame[ids[i]].before.motion[axis]-frame[ids[i-1u]].before.motion[axis]<0.9999{return;}
  let hit=pair_sweep(ids[i-1u],ids[i]);hits[i-1u]=hit;
  if hit.axes!=0u {
   if hit.raw<first {let near=abs(hit.raw-first)<=1e-6;first=hit.raw;safe=select(hit.time,min(safe,hit.time),near);}
   else if abs(hit.raw-first)<=1e-6{safe=min(safe,hit.time);}
  }
 }
 let time=select(1.0,safe,first<=1.0);var positions:array<vec2<f32>,32>;
 for(var i=0u;i<size;i++){
  positions[i]=mix(frame[ids[i]].before.motion.xy,frame[ids[i]].predicted.motion.xy,time);
  if !known(vec2<i32>(floor(positions[i]))){return;}
  if i>0u {
   if positions[i][axis]-positions[i-1u][axis]<0.9999||all(vec2<i32>(floor(positions[i]))==vec2<i32>(floor(positions[i-1u]))){return;}
  }
 }
 // Adjacent constraints are nondecreasing velocities along the sorted axis.
 // PAVA merges only violating touching blocks. A gap splits the constraint
 // graph; a held particle fixes its block at zero velocity (infinite mass).
 var joins:array<bool,31>;
 if first<=1.0 {
  for(var i=1u;i<size;i++){
   let a=mix(frame[ids[i-1u]].before.motion[axis],frame[ids[i-1u]].predicted.motion[axis],first);
   let b=mix(frame[ids[i]].before.motion[axis],frame[ids[i]].predicted.motion[axis],first);
   joins[i-1u]=abs(b-a-1.0)<=0.004||(hits[i-1u].axes!=0u&&abs(hits[i-1u].raw-first)<=1e-6);
  }
 }
 var begins:array<u32,32>;var ends:array<u32,32>;var weights:array<f32,32>;
 var momenta:array<f32,32>;var pinned:array<bool,32>;var speeds:array<f32,32>;var top=0u;
 for(var i=0u;i<size;i++){
  let free=ccd_dynamic(ids[i]);let m=max(settling[frame[ids[i]].before.identity.x].mass,0.0001);
  begins[top]=i;ends[top]=i;weights[top]=select(0.0,m,free);pinned[top]=!free;
  speeds[top]=select(0.0,frame[ids[i]].predicted.motion[axis+2u],free);momenta[top]=weights[top]*speeds[top];top+=1u;
  while top>1u {
   let left=top-2u;let right=top-1u;
   if !joins[begins[right]-1u]||speeds[left]<=speeds[right]{break;}
   ends[left]=ends[right];weights[left]+=weights[right];momenta[left]+=momenta[right];pinned[left]=pinned[left]||pinned[right];
   speeds[left]=select(momenta[left]/max(weights[left],0.0001),0.0,pinned[left]);top-=1u;
  }
 }
 // Publish only after every member and final trajectory has been checked.
 for(var block=0u;block<top;block++){for(var i=begins[block];i<=ends[block];i++){
  let node=ids[i];frame[node].ccd_island_size=size;
  // Phase-local scratch: pool_link reinitializes parent_b before graph use.
  frame[node].parent_b=ACCEPT;
  if first<=1.0&&ccd_dynamic(node){
   var v=frame[node].predicted.motion.zw;v[axis]=speeds[block];
   frame[node].ccd_time=safe;frame[node].ccd_velocity=v;frame[node].ccd_enabled=1u;
  }
 }}
}
