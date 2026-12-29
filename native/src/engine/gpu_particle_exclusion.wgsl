// Deterministic raster exclusion. Source cells and immutable predictions form a
// dependency graph; pointer jumping accepts a whole moving chain in O(log N).
struct FrameState {
 before:Particle,predicted:Particle,
 parent_a:u32,parent_b:u32,peer:u32,reserved:u32,
 bounds:vec4<f32>,ccd_peer:u32,ccd_count:u32,ccd_time:f32,small_island:u32,
 ccd_velocity:vec2<f32>,ccd_enabled:u32,ccd_island_size:u32,
 neighbors:array<u32,8>,
};
@group(0) @binding(8) var<storage,read_write> occupants:array<atomic<u32>>;
@group(0) @binding(9) var<storage,read_write> frame:array<FrameState>;
const ACCEPT:u32=4294967295u;
const REJECT:u32=4294967294u;
fn raster_owner(c:vec2<i32>)->u32 {
 if !known(c){return 0u;}let v=atomicLoad(&occupants[site(c)]);if v==0u{return 0u;}return ~v;
}
fn ticket_slot(ticket:u32)->u32 {return (ticket&65535u)-1u;}
fn endpoint(a:Particle)->vec2<i32>{return vec2<i32>(floor(a.motion.xy));}
@compute @workgroup_size(64)
fn pool_snapshot(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}
 let a=particles[id.x];frame[id.x]=FrameState(a,a,REJECT,REJECT,REJECT,0u,vec4<f32>(0),REJECT,0u,1.0,0u,a.motion.zw,0u,0u,array<u32,8>(REJECT,REJECT,REJECT,REJECT,REJECT,REJECT,REJECT,REJECT));
 if a.identity.y!=0u&&known(endpoint(a)){atomicMax(&occupants[site(endpoint(a))],~a.identity.y);}
}
fn reserve_endpoint(a:Particle){
 if a.identity.y!=0u&&known(endpoint(a)){atomicMax(&claims[site(endpoint(a))],~a.identity.y);}
}
@compute @workgroup_size(64)
fn pool_link(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}
 let old=frame[id.x].before;let a=frame[id.x].predicted;var parent=REJECT;var peer=REJECT;
 if a.identity.y!=0u&&(a.identity.z&65542u)==0u&&known(endpoint(a))
     &&raster_owner(endpoint(old))==a.identity.y {
  let c=endpoint(a);let owner=raster_owner(c);
  // A fully verified closed island commits jointly, including safe cycles.
  // Otherwise a source-cell stayer has precedence over every newcomer.
  if frame[id.x].ccd_island_size>=3u {parent=ACCEPT;}
  else if owner==a.identity.y {parent=ACCEPT;}
  else {
   let winner=~atomicLoad(&claims[site(c)]);
   if owner!=0u {peer=ticket_slot(owner);}else if winner!=a.identity.y {peer=ticket_slot(winner);}
   if winner==a.identity.y {
    if owner==0u {parent=ACCEPT;}
    else if peer<p.info.x&&frame[peer].before.identity.y==owner {
     let other=frame[peer].predicted;
     if any(endpoint(other)!=c)&&(other.identity.z&65542u)==0u {parent=peer;}
    }
   }
  }
 }
 frame[id.x].parent_a=parent;frame[id.x].parent_b=parent;frame[id.x].peer=peer;
}
@compute @workgroup_size(64)
fn jump_even(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}let next=frame[id.x].parent_a;
 var root=next;if next<p.info.x{root=frame[next].parent_a;}frame[id.x].parent_b=root;
}
@compute @workgroup_size(64)
fn jump_odd(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}let next=frame[id.x].parent_b;
 var root=next;if next<p.info.x{root=frame[next].parent_b;}frame[id.x].parent_a=root;
}
fn peer_slope(c:vec2<i32>,side:i32,depth:u32)->bool {
 for(var d=0u;d<=depth;d++){
  let at=c+vec2<i32>(side,i32(d));
  if !empty_site(at)||raster_owner(at)!=0u{return false;}
 }
 return true;
}
fn exclude_commit(index:u32)->Particle {
 var a=frame[index].predicted;let old=frame[index].before;
 if (a.identity.z&6u)!=0u{return a;}
 if frame[index].parent_a==ACCEPT{return a;}
 a.motion.x=old.motion.x;a.motion.y=old.motion.y;
 // Raster contact dissipates only the closing normal component. Momentum
 // exchange/continuous pair CCD are separate solvers, not approximated here.
 let peer=frame[index].peer;
 if peer<p.info.x {
  let delta=frame[peer].before.motion.xy-old.motion.xy;
  let axis=select(0u,1u,abs(delta.y)>=abs(delta.x));
  if a.motion[axis+2u]*delta[axis]>0.0{a.motion[axis+2u]=0.0;}
  let c=endpoint(old);let support=raster_owner(c+vec2<i32>(0,1));
  let policy=settling[a.identity.x];
  // Contact with a resting GPU grain must yield at exposed slopes too, rather
  // than waiting for every layer to become a CPU terrain cell first.
  if axis==1u&&delta.y>0.0&&policy.enabled!=0u&&support!=0u&&support!=a.identity.y {
   let side=select(select(-1,1,(a.identity.y&1u)==0u),i32(sign(a.motion.z)),abs(a.motion.z)>1.0);
   a.motion.z*=policy.retention;
   if peer_slope(c,side,policy.depth){a.motion.z+=f32(side)*100.0/60.0;a.motion.w=8.0;}
   else if peer_slope(c,-side,policy.depth){a.motion.z-=f32(side)*100.0/60.0;a.motion.w=8.0;}
  }
 }
 a.identity.z&=~8u;return a;
}
