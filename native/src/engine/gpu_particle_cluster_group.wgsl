// One workgroup per complete contact job. Shared storage replaces large
// per-invocation private arrays; all stage exits are workgroup-uniform.
var<workgroup> cg_ids:array<u32,32>;
var<workgroup> cg_size:u32;
var<workgroup> cg_valid:u32;
var<workgroup> cg_first:f32;
var<workgroup> cg_safe:f32;
var<workgroup> cg_peak:f32;
var<workgroup> cg_count:u32;
var<workgroup> cg_done:u32;
var<workgroup> cg_colors:u32;
var<workgroup> cg_offsets:array<u32,33>;
var<workgroup> cg_hits:array<SweepHit,496>;
var<workgroup> cg_positions:array<vec2<f32>,32>;
var<workgroup> cg_at:array<vec2<f32>,32>;
var<workgroup> cg_original:array<vec2<f32>,32>;
var<workgroup> cg_velocity:array<vec2<f32>,32>;
var<workgroup> cg_mass:array<f32,32>;
var<workgroup> cg_inverse:array<f32,32>;
var<workgroup> cg_contacts:array<u32,496>;
var<workgroup> cg_lambda:array<vec2<f32>,496>;
var<workgroup> cg_error:array<u32,32>;
var<workgroup> cg_residual:array<f32,32>;
var<workgroup> cg_checks:array<vec4<f32>,32>;
fn cluster_pair(index:u32,size:u32)->vec2<u32>{
 var at=index;for(var a=0u;a+1u<size;a++){let width=size-a-1u;if at<width{return vec2<u32>(a,a+1u+at);}at-=width;}
 return vec2<u32>(0);
}
@compute @workgroup_size(32)
fn ccd_cluster_solve(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
 if lane==0u{
  let root=atomicLoad(&occupants[cluster_queue_offset()+3u+group.x]);
  cg_size=frame[root].parent_a;var node=root;
  for(var i=0u;i<min(cg_size,32u);i++){cg_ids[i]=node;node=frame[node].peer;}
 }
 let size=workgroupUniformLoad(&cg_size);
 if size<17u||size>32u{return;}
 let pairs=size*(size-1u)/2u;var error=0u;
 for(var edge=lane;edge<pairs;edge+=32u){
  let ab=cluster_pair(edge,size);let a=cg_ids[ab.x];let b=cg_ids[ab.y];
  if all(abs(frame[a].before.motion.xy-frame[b].before.motion.xy)<vec2<f32>(0.9999)){error=1u;}
  cg_hits[edge]=pair_sweep(a,b);
 }
 cg_error[lane]=error;workgroupBarrier();
 if lane==0u{
  cg_valid=1u;cg_first=2.0;cg_safe=1.0;
  for(var i=0u;i<32u;i++){if cg_error[i]!=0u{cg_valid=0u;}}
  for(var edge=0u;edge<pairs;edge++){
   let hit=cg_hits[edge];if hit.axes!=0u{
    if hit.raw<cg_first{let near=abs(hit.raw-cg_first)<=1e-6;cg_first=hit.raw;cg_safe=select(hit.time,min(cg_safe,hit.time),near);}
    else if abs(hit.raw-cg_first)<=1e-6{cg_safe=min(cg_safe,hit.time);}
   }
  }
 }
 if workgroupUniformLoad(&cg_valid)==0u{return;}
 let first=workgroupUniformLoad(&cg_first);let safe=workgroupUniformLoad(&cg_safe);
 let time=select(1.0,safe,first<=1.0);error=0u;
 if lane<size{
  let node=cg_ids[lane];let free=ccd_dynamic(node);
  cg_positions[lane]=mix(frame[node].before.motion.xy,frame[node].predicted.motion.xy,time);
  cg_at[lane]=mix(frame[node].before.motion.xy,frame[node].predicted.motion.xy,min(first,1.0));
  cg_original[lane]=select(vec2<f32>(0),frame[node].predicted.motion.zw,free);cg_velocity[lane]=cg_original[lane];
  cg_mass[lane]=max(settling[frame[node].before.identity.x].mass,0.0001);cg_inverse[lane]=select(0.0,1.0/cg_mass[lane],free);
  if !known(vec2<i32>(floor(cg_positions[lane]))){error=1u;}
 }
 workgroupBarrier();
 for(var edge=lane;edge<pairs;edge+=32u){
  let ab=cluster_pair(edge,size);let a=cg_positions[ab.x];let b=cg_positions[ab.y];
  if all(abs(a-b)<vec2<f32>(0.9999))||all(vec2<i32>(floor(a))==vec2<i32>(floor(b))){error=1u;}
 }
 cg_error[lane]=error;workgroupBarrier();
 if lane==0u{
  cg_valid=1u;cg_peak=1.0;
  for(var i=0u;i<32u;i++){if cg_error[i]!=0u{cg_valid=0u;}}
  for(var i=0u;i<size;i++){cg_peak=max(cg_peak,max(abs(cg_original[i].x),abs(cg_original[i].y)));}
 }
 if workgroupUniformLoad(&cg_valid)==0u{return;}
 if first>1.0{if lane<size{frame[cg_ids[lane]].ccd_island_size=size;}return;}
 let peak=workgroupUniformLoad(&cg_peak);let tolerance=0.0001+peak*0.00001;
 for(var edge=lane;edge<pairs;edge+=32u){
  let ab=cluster_pair(edge,size);let a=ab.x;let b=ab.y;let r=abs(cg_at[a]-cg_at[b]);var axes=0u;
  if abs(r.x-1.0)<=0.004&&r.y<=1.004{axes|=1u;}
  if abs(r.y-1.0)<=0.004&&r.x<=1.004{axes|=2u;}
  if cg_hits[edge].axes!=0u&&abs(cg_hits[edge].raw-first)<=1e-6{axes|=cg_hits[edge].axes;}
  var code=REJECT;
  if axes!=0u&&cg_inverse[a]+cg_inverse[b]>0.0{
   let signs=select(0u,1u,cg_at[a].x>=cg_at[b].x)|select(0u,2u,cg_at[a].y>=cg_at[b].y);
   code=a|(b<<5u)|(axes<<10u)|(signs<<12u);
  }
  cg_contacts[edge]=code;
 }
 workgroupBarrier();
 if lane==0u{
  cg_count=0u;cg_done=0u;cg_colors=0u;
  for(var edge=0u;edge<pairs;edge++){let code=cg_contacts[edge];if code!=REJECT{cg_contacts[cg_count]=code;cg_count+=1u;}}
 }
 let count=workgroupUniformLoad(&cg_count);
 var fast_path=false;
 if commands.counts.w==0u{fast_path=contact_path_projection(lane,size,count,tolerance);}
 if !fast_path{
  if lane<size{cg_velocity[lane]=cg_original[lane];}
  workgroupBarrier();
  if lane==0u{
  // Deterministic edge coloring: a color contains no shared endpoints, so
  // every contact in it owns both velocity writes, without float atomics.
  var used:array<u32,32>;var sizes:array<u32,32>;var cursor:array<u32,32>;
  for(var contact=0u;contact<cg_count;contact++){
   let code=cg_contacts[contact];let a=code&31u;let b=(code>>5u)&31u;let available=~(used[a]|used[b]);
   if available==0u{cg_valid=0u;break;}
   let color=firstTrailingBit(available);let bit=1u<<color;used[a]|=bit;used[b]|=bit;
   cg_contacts[contact]=code|(color<<14u);sizes[color]+=1u;cg_colors=max(cg_colors,color+1u);
  }
  cg_offsets[0]=0u;
  for(var color=0u;color<cg_colors;color++){cg_offsets[color+1u]=cg_offsets[color]+sizes[color];cursor[color]=cg_offsets[color];}
  // TOI scratch is dead after contact generation. Reuse its axes word for a
  // stable color bucket, rather than adding another shared-memory array.
  if cg_valid!=0u{for(var contact=0u;contact<cg_count;contact++){
   let code=cg_contacts[contact];let color=(code>>14u)&31u;cg_hits[cursor[color]].axes=code;cursor[color]+=1u;
  }}
 }
 if workgroupUniformLoad(&cg_valid)==0u{return;}
 let colors=workgroupUniformLoad(&cg_colors);
 for(var contact=lane;contact<count;contact+=32u){cg_contacts[contact]=cg_hits[contact].axes;cg_lambda[contact]=vec2<f32>(0);}
 workgroupBarrier();
 // Colors are sequential, contacts within each color execute in parallel.
 // A barrier after every color completes all writes before shared endpoints
 // can be touched by the next color. KKT validation covers the final sweep.
 for(var iteration=0u;iteration<128u;iteration++){
  for(var color=0u;color<colors;color++){
   for(var contact=cg_offsets[color]+lane;contact<cg_offsets[color+1u];contact+=32u){
    let code=cg_contacts[contact];let a=code&31u;let b=(code>>5u)&31u;let denominator=cg_inverse[a]+cg_inverse[b];
    for(var axis=0u;axis<2u;axis++){if (code&(1u<<(10u+axis)))!=0u{
     let normal=select(-1.0,1.0,(code&(1u<<(12u+axis)))!=0u);
     let relative=(cg_velocity[a][axis]-cg_velocity[b][axis])*normal;
     let next=max(0.0,cg_lambda[contact][axis]-relative/denominator);let change=next-cg_lambda[contact][axis];cg_lambda[contact][axis]=next;
     cg_velocity[a][axis]+=normal*change*cg_inverse[a];cg_velocity[b][axis]-=normal*change*cg_inverse[b];
    }}
   }
   workgroupBarrier();
  }
  var residual=0.0;
  for(var contact=lane;contact<count;contact+=32u){
   let code=cg_contacts[contact];let a=code&31u;let b=(code>>5u)&31u;let denominator=cg_inverse[a]+cg_inverse[b];
   for(var axis=0u;axis<2u;axis++){if (code&(1u<<(10u+axis)))!=0u{
    let normal=select(-1.0,1.0,(code&(1u<<(12u+axis)))!=0u);let relative=(cg_velocity[a][axis]-cg_velocity[b][axis])*normal;
    let next=max(0.0,cg_lambda[contact][axis]-relative/denominator);
    residual=max(residual,max(max(0.0,-relative),abs(next-cg_lambda[contact][axis])*max(cg_inverse[a],cg_inverse[b])));
   }}
  }
  cg_residual[lane]=residual;workgroupBarrier();
  if lane==0u{
   var worst=0.0;for(var i=0u;i<32u;i++){worst=max(worst,cg_residual[i]);}cg_done=select(0u,1u,worst<=tolerance);
  }
  if workgroupUniformLoad(&cg_done)!=0u{break;}
 }
 }else{if lane==0u{cg_done=1u;}}
 if workgroupUniformLoad(&cg_done)==0u{return;}
 cg_checks[lane]=vec4<f32>(0);cg_error[lane]=0u;
 if lane<size{
  if !all(abs(cg_velocity[lane])<vec2<f32>(3.0e38)){cg_error[lane]=1u;}
  let before=cg_original[lane]/peak;let after=cg_velocity[lane]/peak;
  cg_checks[lane]=vec4<f32>(cg_mass[lane]*dot(before,before),cg_mass[lane]*dot(after,after),cg_mass[lane]*(cg_velocity[lane]-cg_original[lane])/peak);
 }
 workgroupBarrier();
 if lane==0u{
  var total=vec4<f32>(0);var mass=0.0;var all_free=true;cg_valid=1u;
  for(var i=0u;i<size;i++){total+=cg_checks[i];mass+=cg_mass[i];all_free=all_free&&cg_inverse[i]>0.0;if cg_error[i]!=0u{cg_valid=0u;}}
  if total.y>total.x+max(1.0,total.x)*0.00002{cg_valid=0u;}
  if all_free&&any(abs(total.zw)>vec2<f32>(max(1.0,mass)*0.00002)){cg_valid=0u;}
 }
 if workgroupUniformLoad(&cg_valid)==0u{return;}
 if lane==0u{atomicOr(&occupants[cluster_queue_offset()+3u+group.x],select(1073741824u,2147483648u,fast_path));}
 if lane<size{
  let node=cg_ids[lane];frame[node].ccd_island_size=size;
  if cg_inverse[lane]>0.0{frame[node].ccd_time=safe;frame[node].ccd_velocity=cg_velocity[lane];frame[node].ccd_enabled=1u;}
 }
}
