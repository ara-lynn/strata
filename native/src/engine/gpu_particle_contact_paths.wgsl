// A projection onto a subset is also the full mass-metric projection if its
// minimizer satisfies every omitted constraint. Here the subset is a disjoint
// collinear path cover per axis; PAVA with zero-speed pins gives its f32 minimizer.
var<workgroup> cg_paths:array<vec2<u32>,32>;
var<workgroup> cg_fast:u32;
const PATH_PREV:u32=63u;
const PATH_END:u32=1984u;
const PATH_PIN:u32=2048u;
fn contact_block_speed(axis:u32,node:u32)->f32{
 let block=cg_hits[axis*32u+node];if (block.axes&PATH_PIN)!=0u{return 0.0;}let end=(block.axes>>6u)&31u;
 return select(block.raw/block.time,cg_original[node][axis],end==node);
}
fn contact_path_projection(lane:u32,size:u32,count:u32,tolerance:f32)->bool{
 var error=0u;
 if lane<size{
  cg_paths[lane]=vec2<u32>(0);
  for(var axis=0u;axis<2u;axis++){
   var next=0u;var previous=0u;var predecessor=0u;
   for(var e=0u;e<count;e++){
    let code=cg_contacts[e];let a=code&31u;let b=(code>>5u)&31u;
    if (code&(1u<<(10u+axis)))==0u||(a!=lane&&b!=lane){continue;}
    let peer=select(a,b,a==lane);
    if cg_at[peer][1u-axis]!=cg_at[lane][1u-axis]{continue;}
    if cg_at[peer][axis]>cg_at[lane][axis]{if next!=0u{error=1u;}next=peer+1u;}
    else if cg_at[peer][axis]<cg_at[lane][axis]{previous+=1u;predecessor=peer+1u;}
   }
   if previous>1u{error=1u;}
   cg_paths[lane][axis]=next|select(0u,64u,previous!=0u)|(predecessor<<7u);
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
    let free=cg_inverse[node]>0.0;let mass=select(0.0,cg_mass[node],free);
    cg_hits[axis*32u+node]=SweepHit(mass,previous|(node<<6u)|select(PATH_PIN,0u,free),mass*cg_original[node][axis]);top=node;
    loop{
     let r=axis*32u+top;let prev=cg_hits[r].axes&63u;if prev==0u{break;}
     let left=prev-1u;let l=axis*32u+left;
     if contact_block_speed(axis,left)<=contact_block_speed(axis,top){break;}
     cg_hits[l].time+=cg_hits[r].time;cg_hits[l].raw+=cg_hits[r].raw;
     cg_hits[l].axes=(cg_hits[l].axes&(PATH_PREV|PATH_PIN))|(cg_hits[r].axes&(PATH_END|PATH_PIN));top=left;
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
 // Certify free runs separately. A fixed node has no stationarity equation;
 // its nonnegative incident flows represent the external support reaction.
 var residual=0.0;
 if lane<size&&cg_inverse[lane]>0.0{for(var axis=0u;axis<2u;axis++){
  let predecessor=(cg_paths[lane][axis]>>7u)&63u;
  if predecessor!=0u&&cg_inverse[predecessor-1u]>0.0{continue;}
  let left_pin=predecessor!=0u;var right_pin=false;
  var node=lane;var total=0.0;var minimum=0.0;var mass=0.0;
  if left_pin{for(var n=0u;n<size;n++){
   total+=cg_mass[node]*(cg_original[node][axis]-cg_velocity[node][axis]);minimum=min(minimum,total);
   let next=cg_paths[node][axis]&63u;if next==0u{break;}
   if cg_inverse[next-1u]==0.0{right_pin=true;break;}node=next-1u;
  }}
  // Closed runs can exchange reaction with both anchors. A free-ended run
  // must end with zero flux. An unanchored start always has zero input flux.
  var balance=0.0;
  if left_pin{balance=select(max(0.0,-total),max(0.0,-minimum),right_pin);}
  if left_pin{
   let relative=cg_velocity[lane][axis];let projected=max(0.0,balance-relative/cg_inverse[lane]);
   residual=max(residual,max(max(0.0,-relative),abs(projected-balance)*cg_inverse[lane]));
  }
  node=lane;
  for(var n=0u;n<size;n++){
   balance+=cg_mass[node]*(cg_original[node][axis]-cg_velocity[node][axis]);mass+=cg_mass[node];
   let next=cg_paths[node][axis]&63u;
   if next==0u{residual=max(residual,abs(balance)/max(mass,0.0001));break;}
   let peer=next-1u;let relative=cg_velocity[peer][axis]-cg_velocity[node][axis];let impulse=max(0.0,balance);
   let projected=max(0.0,impulse-relative/(cg_inverse[node]+cg_inverse[peer]));let inv=max(cg_inverse[node],cg_inverse[peer]);
   residual=max(residual,max(max(0.0,-relative),max(abs(projected-impulse)*inv,max(0.0,-balance)*inv)));
   if cg_inverse[peer]==0.0{break;}node=peer;
  }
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
