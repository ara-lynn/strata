// Closed inert islands of at most four grains. A complete broad-phase component
// is required before any result is published; overflow leaves raster fallback.
const PARTITIONS:array<u32,15>=array<u32,15>(0u,4u,16u,20u,36u,64u,68u,80u,84u,100u,132u,144u,148u,164u,228u);
fn island_axis(ids:array<u32,4>,size:u32,at:array<vec2<f32>,4>,contacts:array<u32,6>,axis:u32)->vec4<f32> {
 var original=vec4<f32>(0);var masses=vec4<f32>(0);var dynamic=vec4<u32>(0);
 var used=0u;for(var edge=0u;edge<6u;edge++){used|=contacts[edge];}
 for(var i=0u;i<size;i++){
  dynamic[i]=select(0u,1u,ccd_dynamic(ids[i]));
  original[i]=select(0.0,frame[ids[i]].predicted.motion[axis+2u],dynamic[i]!=0u);
  masses[i]=max(settling[frame[ids[i]].before.identity.x].mass,0.0001);
 }
 if (used&(1u<<axis))==0u{return original;}
 var best=vec4<f32>(0);var best_cost=1e30;
 // Every optimal mass-metric projection has equal-velocity blocks. All 15
 // partitions of four vertices are enumerated, not an iterative impulse guess.
 for(var k=0u;k<15u;k++){
  let code=PARTITIONS[k];var mass=vec4<f32>(0);var momentum=vec4<f32>(0);var pinned=vec4<u32>(0);
  var members=vec4<u32>(0);var single=vec4<f32>(0);
  for(var i=0u;i<size;i++){
   let group=(code>>(2u*i))&3u;
   members[group]+=1u;single[group]=original[i];
   if dynamic[i]!=0u{mass[group]+=masses[i];momentum[group]+=masses[i]*original[i];}else{pinned[group]=1u;}
  }
  var speed=vec4<f32>(0);
  for(var g=0u;g<4u;g++){if pinned[g]==0u&&mass[g]>0.0{speed[g]=select(momentum[g]/mass[g],single[g],members[g]==1u);}}
  var candidate=vec4<f32>(0);var cost=0.0;
  for(var i=0u;i<size;i++){
   candidate[i]=speed[(code>>(2u*i))&3u];
   if dynamic[i]!=0u{let d=candidate[i]-original[i];cost+=masses[i]*d*d;}
  }
  var valid=true;var edge=0u;
  for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
   let normal=select(-1.0,1.0,at[a][axis]-at[b][axis]>=0.0);
   if (contacts[edge]&(1u<<axis))!=0u&&(candidate[a]-candidate[b])*normal<0.0{valid=false;}
   edge+=1u;
  }}
  if valid&&cost<best_cost{best_cost=cost;best=candidate;}
 }
 return best;
}
@compute @workgroup_size(64)
fn ccd_islands(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 let count=frame[id.x].ccd_count;if count==0u||count>=4u{return;}
 // Isolated pairs retain their restitution-capable fast path.
 if count==1u {let peer=frame[id.x].ccd_peer;if peer<p.info.x&&frame[peer].ccd_count==1u&&frame[peer].ccd_peer==id.x{return;}}
 // A lower-ticket direct neighbour already proves this node cannot lead the
 // component. Avoid duplicate BFS, especially across long fallback chains.
 let ticket=frame[id.x].before.identity.y;
 for(var n=0u;n<count;n++){
  if frame[frame[id.x].neighbors[n]].before.identity.y<ticket{return;}
 }
 var ids=array<u32,4>(id.x,REJECT,REJECT,REJECT);var size=1u;var cursor=0u;
 loop {
  if cursor>=size{break;}
  let node=ids[cursor];let degree=frame[node].ccd_count;
  if degree>=4u||!(ccd_dynamic(node)||ccd_held(node))||materials[frame[node].before.identity.x].contact.y!=0.0{return;}
  if raster_owner(endpoint(frame[node].before))!=frame[node].before.identity.y{return;}
  for(var n=0u;n<degree;n++){
   let peer=frame[node].neighbors[n];if peer>=p.info.x||frame[peer].before.identity.y==0u{return;}
   var present=false;for(var i=0u;i<size;i++){present=present||ids[i]==peer;}
   if !present {if size==4u{return;}ids[size]=peer;size+=1u;}
  }
  cursor+=1u;
 }
 if size<3u{return;}
 // Canonical tickets define the leader and all accumulation/tie-breaking order.
 for(var i=0u;i<size;i++){for(var j=i+1u;j<size;j++){
  if frame[ids[j]].before.identity.y<frame[ids[i]].before.identity.y {let tmp=ids[i];ids[i]=ids[j];ids[j]=tmp;}
 }}
 if ids[0]!=id.x{return;}
 var hits:array<SweepHit,6>;var first=2.0;var safe=1.0;var edge=0u;
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  let r=frame[ids[a]].before.motion.xy-frame[ids[b]].before.motion.xy;
  if all(abs(r)<vec2<f32>(0.9999)){return;}
  let hit=pair_sweep(ids[a],ids[b]);hits[edge]=hit;edge+=1u;
  if hit.axes!=0u {
   if hit.raw<first {let near=abs(hit.raw-first)<=1e-6;first=hit.raw;safe=select(hit.time,min(safe,hit.time),near);}
   else if abs(hit.raw-first)<=1e-6{safe=min(safe,hit.time);}
  }
 }}
 // Every final path is a prefix of the checked linear forecast. Publish the
 // closed-component certificate even without an impact: a later raster rollback
 // must not freeze a subset and invalidate another member's safe trajectory.
 let final_time=select(1.0,safe,first<=1.0);var final_positions:array<vec2<f32>,4>;
 for(var i=0u;i<size;i++){
  final_positions[i]=mix(frame[ids[i]].before.motion.xy,frame[ids[i]].predicted.motion.xy,final_time);
  if !known(vec2<i32>(floor(final_positions[i]))){return;}
 }
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  if all(abs(final_positions[a]-final_positions[b])<vec2<f32>(0.9999))||all(vec2<i32>(floor(final_positions[a]))==vec2<i32>(floor(final_positions[b]))){return;}
 }}
 for(var i=0u;i<size;i++){frame[ids[i]].ccd_island_size=size;frame[ids[i]].small_island=1u;}
 if first>1.0{return;}
 var at:array<vec2<f32>,4>;
 for(var i=0u;i<size;i++){at[i]=mix(frame[ids[i]].before.motion.xy,frame[ids[i]].predicted.motion.xy,first);}
 var contacts=array<u32,6>(0u,0u,0u,0u,0u,0u);edge=0u;
 for(var a=0u;a<size;a++){for(var b=a+1u;b<size;b++){
  let r=abs(at[a]-at[b]);var axes=0u;
  // Include touching non-closing neighbours: another impulse may close them at
  // this same instant. This is what makes a simultaneous chain a group solve.
  if abs(r.x-1.0)<=0.004&&r.y<=1.004{axes|=1u;}
  if abs(r.y-1.0)<=0.004&&r.x<=1.004{axes|=2u;}
  if hits[edge].axes!=0u&&abs(hits[edge].raw-first)<=1e-6{axes|=hits[edge].axes;}
  contacts[edge]=axes;edge+=1u;
 }}
 let vx=island_axis(ids,size,at,contacts,0u);let vy=island_axis(ids,size,at,contacts,1u);
 for(var i=0u;i<size;i++){
  if ccd_dynamic(ids[i]) {
   frame[ids[i]].ccd_time=safe;frame[ids[i]].ccd_velocity=vec2<f32>(vx[i],vy[i]);
   frame[ids[i]].ccd_enabled=1u;frame[ids[i]].ccd_island_size=size;
  }
 }
}
