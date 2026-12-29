// GPU-only job discovery. Scratch peer links and parent_a size live only until
// pool_link reinitializes the raster graph; no CPU list/readback is involved.
fn cluster_queue_offset()->u32 {
 let bins=ccd_bins();return ccd_summary_offset()+u32(bins.x*bins.y)*ccd_summaries();
}
@compute @workgroup_size(64)
fn ccd_cluster_jobs(@builtin(global_invocation_id) id:vec3<u32>){
 let queue=cluster_queue_offset();
 if id.x==0u{atomicStore(&occupants[queue+1u],1u);atomicStore(&occupants[queue+2u],1u);}
 if id.x>=p.info.x||frame[id.x].before.identity.y==0u{return;}
 if frame[id.x].small_island!=0u||frame[id.x].parent_b==ACCEPT||frame[id.x].parent_a==ACCEPT{return;}
 let count=frame[id.x].ccd_count;if count==0u||count>=9u{return;}
 if count==1u{let peer=frame[id.x].ccd_peer;if frame[peer].ccd_count==1u{return;}}
 let ticket=frame[id.x].before.identity.y;
 for(var n=0u;n<count;n++){if frame[frame[id.x].neighbors[n]].before.identity.y<ticket{return;}}
 var ids:array<u32,32>;ids[0]=id.x;var size=1u;var cursor=0u;
 loop {
  if cursor>=size{break;}
  let node=ids[cursor];let degree=frame[node].ccd_count;
  if degree>=9u||!(ccd_dynamic(node)||ccd_held(node))||materials[frame[node].before.identity.x].contact.y!=0.0{return;}
  if raster_owner(endpoint(frame[node].before))!=frame[node].before.identity.y{return;}
  for(var n=0u;n<degree;n++){
   let peer=frame[node].neighbors[n];if peer>=p.info.x||frame[peer].before.identity.y==0u{return;}
   var present=false;for(var i=0u;i<size;i++){present=present||ids[i]==peer;}
   if !present{if size==32u{return;}ids[size]=peer;size+=1u;}
  }
  cursor+=1u;
 }
 if size<=16u{return;}
 for(var i=0u;i<size;i++){for(var j=i+1u;j<size;j++){
  if frame[ids[j]].before.identity.y<frame[ids[i]].before.identity.y{let tmp=ids[i];ids[i]=ids[j];ids[j]=tmp;}
 }}
 if ids[0]!=id.x{return;}
 for(var i=0u;i<size;i++){frame[ids[i]].peer=select(REJECT,ids[min(i+1u,size-1u)],i+1u<size);}
 frame[id.x].parent_a=size;
 // At most one job per invocation, and fewer jobs than live slots. Queue
 // capacity equals slot capacity, so indirect X can never exceed its storage.
 let job=atomicAdd(&occupants[queue],1u);atomicStore(&occupants[queue+3u+job],id.x);
}
