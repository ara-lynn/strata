// Bounded pair/small-island CCD. Larger swept groups retain raster exclusion;
// no candidate overflow or global N*N scan.
const BIN_SIDE:i32=16;
fn ccd_bins()->vec2<i32>{return (p.grid.zw+vec2<i32>(BIN_SIDE-1))/BIN_SIDE;}
fn ccd_words()->u32{return (arrayLength(&frame)+31u)/32u;}
fn ccd_summaries()->u32{return (ccd_words()+31u)/32u;}
fn ccd_offset()->u32{return u32(p.grid.z*p.grid.w);}
fn ccd_summary_offset()->u32 {let bins=ccd_bins();return ccd_offset()+u32(bins.x*bins.y)*ccd_words();}
fn bin_low(b:vec4<f32>)->vec2<i32>{return max(vec2<i32>(0),vec2<i32>(floor((b.xy-vec2<f32>(p.grid.xy))/f32(BIN_SIDE))));}
fn bin_high(b:vec4<f32>)->vec2<i32>{return min(ccd_bins()-vec2<i32>(1),vec2<i32>(floor((b.zw-vec2<f32>(p.grid.xy))/f32(BIN_SIDE))));}
fn swept_overlap(a:vec4<f32>,b:vec4<f32>)->bool{return all(a.xy<=b.zw)&&all(b.xy<=a.zw);}
@compute @workgroup_size(64)
fn ccd_build(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 let a=frame[id.x].before.motion.xy;let b=frame[id.x].predicted.motion.xy;
 var bounds=vec4<f32>(min(a,b)-0.5,max(a,b)+0.5);
 if frame[id.x].reserved==2u {bounds=frame[id.x].bounds;}
 frame[id.x].bounds=bounds;
 let lo=bin_low(bounds);let hi=bin_high(bounds);let bins=ccd_bins();let word=id.x/32u;
 for(var y=lo.y;y<=hi.y;y++){for(var x=lo.x;x<=hi.x;x++){
  let bin=u32(y*bins.x+x);
  atomicOr(&occupants[ccd_offset()+bin*ccd_words()+word],1u<<(id.x%32u));
  atomicOr(&occupants[ccd_summary_offset()+bin*ccd_summaries()+word/32u],1u<<(word%32u));
 }}
}
@compute @workgroup_size(64)
fn ccd_candidates(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 let bounds=frame[id.x].bounds;let lo=bin_low(bounds);let hi=bin_high(bounds);let bins=ccd_bins();
 var found=array<u32,8>(REJECT,REJECT,REJECT,REJECT,REJECT,REJECT,REJECT,REJECT);var count=0u;let summaries=((p.info.x+31u)/32u+31u)/32u;
 for(var y=lo.y;y<=hi.y;y++){for(var x=lo.x;x<=hi.x;x++){
  let bin=u32(y*bins.x+x);
  for(var s=0u;s<summaries;s++){
   var summary=atomicLoad(&occupants[ccd_summary_offset()+bin*ccd_summaries()+s]);
   while summary!=0u {
    let word=s*32u+firstTrailingBit(summary);summary&=summary-1u;
    var bits=atomicLoad(&occupants[ccd_offset()+bin*ccd_words()+word]);
    while bits!=0u {
     let peer=word*32u+firstTrailingBit(bits);bits&=bits-1u;
     if peer==id.x||peer>=p.info.x{continue;}
     var repeated=false;for(var i=0u;i<count;i++){repeated=repeated||found[i]==peer;}
     if repeated{continue;}
     if frame[peer].before.identity.y!=0u&&swept_overlap(bounds,frame[peer].bounds){
      if count==8u {frame[id.x].neighbors=found;frame[id.x].ccd_peer=REJECT;frame[id.x].ccd_count=9u;return;}
      found[count]=peer;count+=1u;
     }
    }
   }
  }
 }}
 frame[id.x].neighbors=found;frame[id.x].ccd_peer=select(REJECT,found[0],count==1u);frame[id.x].ccd_count=count;
}
fn ccd_dynamic(i:u32)->bool {
 return (frame[i].predicted.identity.z&65542u)==0u&&frame[i].reserved==0u;
}
fn ccd_held(i:u32)->bool{return (frame[i].predicted.identity.z&65536u)!=0u;}
struct SweepHit {time:f32,axes:u32,raw:f32};
fn pair_sweep(a:u32,b:u32)->SweepHit {
 let r=frame[a].before.motion.xy-frame[b].before.motion.xy;
 let d=(frame[a].predicted.motion.xy-frame[a].before.motion.xy)-(frame[b].predicted.motion.xy-frame[b].before.motion.xy);
 // Initial continuous overlaps are a different packing problem. Never erase a
 // particle or invent a contact normal to hide invalid input.
 if all(abs(r)<vec2<f32>(0.9999)){return SweepHit(1.0,0u,1.0);}
 var enter=-1e30;var leave=1e30;var axes=0u;
 for(var k=0u;k<2u;k++){
  if abs(d[k])<1e-8 {if abs(r[k])>=0.999999{return SweepHit(1.0,0u,1.0);}}
  else {
   let a=(-1.0-r[k])/d[k];let b=(1.0-r[k])/d[k];let near=min(a,b);let far=max(a,b);
   if near>enter+1e-6{enter=near;axes=1u<<k;}else if abs(near-enter)<=1e-6{axes|=1u<<k;}
   leave=min(leave,far);
  }
 }
 if enter< -1e-6||enter>1.0||leave<max(0.0,enter){return SweepHit(1.0,0u,1.0);}
 var valid=0u;var rate=1e30;
 for(var k=0u;k<2u;k++){
  let normal=select(-1.0,1.0,r[k]+d[k]*enter>=0.0);
  if (axes&(1u<<k))!=0u&&d[k]*normal< -1e-7 {valid|=1u<<k;rate=min(rate,abs(d[k]));}
 }
 if valid==0u{return SweepHit(1.0,0u,1.0);}
 return SweepHit(max(0.0,enter-0.002/max(rate,1e-6)),valid,max(0.0,enter));
}
@compute @workgroup_size(64)
fn ccd_contacts(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x||frame[id.x].ccd_count!=1u{return;}
 let peer=frame[id.x].ccd_peer;
 if peer>=p.info.x||frame[peer].ccd_count!=1u||frame[peer].ccd_peer!=id.x{return;}
 if !(ccd_dynamic(id.x)||ccd_held(id.x))||!(ccd_dynamic(peer)||ccd_held(peer)){return;}
 let lower=frame[id.x].before.identity.y<frame[peer].before.identity.y;
 let a=select(peer,id.x,lower);let b=select(id.x,peer,lower);let hit=pair_sweep(a,b);
 if hit.axes==0u||!ccd_dynamic(id.x){return;}
 let ma=max(settling[frame[a].before.identity.x].mass,0.0001);let mb=max(settling[frame[b].before.identity.x].mass,0.0001);
 let ia=select(0.0,1.0/ma,ccd_dynamic(a));let ib=select(0.0,1.0/mb,ccd_dynamic(b));
 let va=select(vec2<f32>(0),frame[a].predicted.motion.zw,ccd_dynamic(a));
 let vb=select(vec2<f32>(0),frame[b].predicted.motion.zw,ccd_dynamic(b));
 let restitution=min(materials[frame[a].before.identity.x].contact.y,materials[frame[b].before.identity.x].contact.y);
 var velocity=frame[id.x].predicted.motion.zw;
 for(var k=0u;k<2u;k++){
  if (hit.axes&(1u<<k))==0u{continue;}
  // Algebraic 1D impulse: canonical evaluation gives the two participants equal
  // and opposite momentum changes; tangential components are untouched.
  if ia>0.0&&ib>0.0 {
   // Centre-of-mass form avoids subtracting nearly equal large impulses for
   // equal masses. Inelastic partners receive bit-identical normal speeds.
   let total=ma+mb;let mean=(ma*va[k]+mb*vb[k])/total;
   let relative=restitution*(va[k]-vb[k])/total;
   velocity[k]=select(mean+ma*relative,mean-mb*relative,id.x==a);
  }else{velocity[k]= -restitution*velocity[k];}
 }
 frame[id.x].ccd_time=hit.time;frame[id.x].ccd_velocity=velocity;frame[id.x].ccd_enabled=1u;
}
@compute @workgroup_size(64)
fn ccd_apply(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=p.info.x{return;}
 var a=frame[id.x].predicted;
 if frame[id.x].ccd_enabled!=0u {
  a.motion=vec4<f32>(mix(frame[id.x].before.motion.xy,a.motion.xy,frame[id.x].ccd_time),frame[id.x].ccd_velocity);
  frame[id.x].predicted=a;
 }
 reserve_endpoint(a);
}
