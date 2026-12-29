// A projection onto a subset is also the full mass-metric projection if its
// minimizer satisfies every omitted constraint. Here the subset is a disjoint
// collinear path cover per axis; PAVA gives its exact (f32) minimizer.
var<workgroup> cg_paths:array<vec2<u32>,32>;
var<workgroup> cg_fast:u32;
fn contact_block_speed(axis:u32,node:u32)->f32{
 let block=cg_hits[axis*32u+node];let end=(block.axes>>6u)&31u;
 return select(block.raw/block.time,cg_original[node][axis],end==node);
}
fn contact_path_projection(lane:u32,size:u32,count:u32,tolerance:f32)->bool{
 var error=0u;
 if lane<size{
  cg_paths[lane]=vec2<u32>(0);
  if cg_inverse[lane]==0.0{error=1u;}
  for(var axis=0u;axis<2u;axis++){
   var next=0u;var previous=0u;
   for(var e=0u;e<count;e++){
    let code=cg_contacts[e];let a=code&31u;let b=(code>>5u)&31u;
    if (code&(1u<<(10u+axis)))==0u||(a!=lane&&b!=lane){continue;}
    let peer=select(a,b,a==lane);
    if cg_at[peer][1u-axis]!=cg_at[lane][1u-axis]{continue;}
    if cg_at[peer][axis]>cg_at[lane][axis]{if next!=0u{error=1u;}next=peer+1u;}
    else if cg_at[peer][axis]<cg_at[lane][axis]{previous+=1u;}
   }
   if previous>1u{error=1u;}
   cg_paths[lane][axis]=next|select(0u,64u,previous!=0u);
  }
 }
 cg_error[lane]=error;workgroupBarrier();
 if lane==0u{cg_fast=1u;for(var i=0u;i<32u;i++){if cg_error[i]!=0u{cg_fast=0u;}}}
 if workgroupUniformLoad(&cg_fast)==0u{return false;}
 // Axes run sequentially so even vector read/modify/write lowering cannot
 // race between two path leaders writing different components of one node.
 for(var axis=0u;axis<2u;axis++){
  if lane<size&&(cg_paths[lane][axis]&64u)==0u{
   var node=lane;var top=REJECT;
   for(var n=0u;n<size;n++){
    let previous=select(top+1u,0u,top==REJECT);
    cg_hits[axis*32u+node]=SweepHit(cg_mass[node],previous|(node<<6u),cg_mass[node]*cg_original[node][axis]);top=node;
    loop{
     let r=axis*32u+top;let prev=cg_hits[r].axes&63u;if prev==0u{break;}
     let left=prev-1u;let l=axis*32u+left;
     if contact_block_speed(axis,left)<=contact_block_speed(axis,top){break;}
     cg_hits[l].time+=cg_hits[r].time;cg_hits[l].raw+=cg_hits[r].raw;
     cg_hits[l].axes=(cg_hits[l].axes&63u)|(cg_hits[r].axes&1984u);top=left;
    }
    let next=cg_paths[node][axis]&63u;if next==0u{break;}node=next-1u;
   }
   loop{
    if top==REJECT{break;}
    let block=cg_hits[axis*32u+top];let end=(block.axes>>6u)&31u;let speed=contact_block_speed(axis,top);node=top;
    for(var n=0u;n<size;n++){
     cg_velocity[node][axis]=speed;if node==end{break;}node=(cg_paths[node][axis]&63u)-1u;
    }
    let prev=block.axes&63u;top=select(prev-1u,REJECT,prev==0u);
   }
  }
  workgroupBarrier();
 }
 // Prefix flows are the path dual certificate: nonnegative impulses,
 // complementarity, and zero total momentum change on each free path.
 var residual=0.0;
 if lane<size{for(var axis=0u;axis<2u;axis++){
  if (cg_paths[lane][axis]&64u)!=0u{continue;}
  var node=lane;var balance=0.0;var mass=0.0;
  for(var n=0u;n<size;n++){
   balance+=cg_mass[node]*(cg_original[node][axis]-cg_velocity[node][axis]);mass+=cg_mass[node];
   let next=cg_paths[node][axis]&63u;if next==0u{break;}let peer=next-1u;
   let relative=cg_velocity[peer][axis]-cg_velocity[node][axis];let impulse=max(0.0,balance);
   let projected=max(0.0,impulse-relative/(cg_inverse[node]+cg_inverse[peer]));
   let inv=max(cg_inverse[node],cg_inverse[peer]);
   residual=max(residual,max(max(0.0,-relative),max(abs(projected-impulse)*inv,max(0.0,-balance)*inv)));node=peer;
  }
  residual=max(residual,abs(balance)/max(mass,0.0001));
 }}
 for(var e=lane;e<count;e+=32u){
  let code=cg_contacts[e];let a=code&31u;let b=(code>>5u)&31u;
  for(var axis=0u;axis<2u;axis++){if (code&(1u<<(10u+axis)))!=0u{
   let normal=select(-1.0,1.0,(code&(1u<<(12u+axis)))!=0u);
   residual=max(residual,max(0.0,-(cg_velocity[a][axis]-cg_velocity[b][axis])*normal));
  }}
 }
 cg_residual[lane]=residual;workgroupBarrier();
 if lane==0u{var worst=0.0;for(var i=0u;i<32u;i++){worst=max(worst,cg_residual[i]);}cg_fast=select(0u,1u,worst<=tolerance);}
 return workgroupUniformLoad(&cg_fast)!=0u;
}
