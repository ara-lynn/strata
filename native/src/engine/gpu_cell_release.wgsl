// Snapshot-based granular cell proposals. No world edits or material identities.
struct Policy {enabled:u32,depth:u32,period:u32,diagonal:u32};
struct Params {grid:vec4<i32>,rect:vec4<i32>,tiles:vec4<i32>,step:vec4<u32>};
struct Particle {motion:vec4<f32>,identity:vec4<u32>};
struct Events {count:u32,total:u32,b:u32,c:u32,values:array<Particle>};
@group(0) @binding(0) var<storage,read> cells:array<u32>;
@group(0) @binding(1) var<storage,read> policies:array<Policy>;
@group(0) @binding(2) var<storage,read> awake:array<u32>;
@group(0) @binding(3) var<uniform> p:Params;
@group(0) @binding(4) var<storage,read_write> proposals:array<u32>;
@group(0) @binding(5) var<storage,read_write> groups:array<u32>;
@group(0) @binding(6) var<storage,read_write> events:Events;
var<workgroup> scan:array<u32,64>;
fn sample(c:vec2<i32>)->u32 {
 let q=c-p.grid.xy;
 if any(q<vec2<i32>(0))||any(q>=p.grid.zw){return 4294967295u;}
 return cells[u32(q.y*p.grid.z+q.x)];
}
fn position(n:u32)->vec2<i32> {
 let x=i32(n%u32(p.rect.z));let y=i32(n/u32(p.rect.z));
 return p.rect.xy+vec2<i32>(select(p.rect.z-1-x,x,p.step.y!=0u),p.rect.w-1-y);
}
fn slope(c:vec2<i32>,side:i32,depth:u32)->bool {
 for(var d=0u;d<=depth;d++){if sample(c+vec2<i32>(side,i32(d)))!=0u{return false;}}
 return true;
}
fn propose(n:u32)->u32 {
 let c=position(n);let t=c/32-p.tiles.xy;
 // Rect may cross the world edge: never treat unresident terrain as air.
 if any(c<vec2<i32>(0))||any(t<vec2<i32>(0))||any(t>=p.tiles.zw){return 0u;}
 if awake[u32(t.y*p.tiles.z+t.x)]==0u{return 0u;}
 let m=sample(c);if m==0u||m>=256u{return 0u;}
 let policy=policies[m];if policy.enabled==0u{return 0u;}
 let below=sample(c+vec2<i32>(0,1));
 if below==0u{return m|256u;}
 let side=select(-1,1,p.step.y!=0u);
 if slope(c,side,policy.depth){return m|512u|select(0u,2048u,side>0);}
 if slope(c,-side,policy.depth){return m|512u|select(0u,2048u,side<0);}
 if policy.diagonal==0u||(p.step.x/2u)%policy.period!=0u{return 0u;}
 for(var i=0;i<2;i++){
  let dx=select(-side,side,i==0);
  if sample(c+vec2<i32>(dx,0))==0u&&sample(c+vec2<i32>(dx,1))==0u{
   return m|768u|select(0u,2048u,dx>0);
  }
 }
 return 0u;
}
@compute @workgroup_size(64)
fn classify(@builtin(global_invocation_id) id:vec3<u32>,@builtin(local_invocation_index) lane:u32,@builtin(workgroup_id) group:vec3<u32>){
 let count=u32(p.rect.z*p.rect.w);var code=0u;
 if id.x<count{code=propose(id.x);proposals[id.x]=code;}
 scan[lane]=select(0u,1u,code!=0u);workgroupBarrier();
 for(var span=32u;span>0u;span/=2u){if lane<span{scan[lane]+=scan[lane+span];}workgroupBarrier();}
 if lane==0u{groups[group.x]=scan[0];}
}
@compute @workgroup_size(1)
fn offsets(){
 let count=(u32(p.rect.z*p.rect.w)+63u)/64u;var total=0u;
 for(var i=0u;i<count;i++){let n=groups[i];groups[i]=total;total+=n;}
 events.total=total;events.count=min(total,p.step.z-1u);
 // Overflow is explicit. Only the deterministic prefix is proposed; the world
 // remains unchanged until confirmation, and the caller re-arms deferred tiles.
 if total>=p.step.z {
  events.count=p.step.z;
  events.values[p.step.z-1u]=Particle(vec4<f32>(vec2<f32>(p.rect.xy),vec2<f32>(p.rect.zw)),vec4<u32>(0u,4294967295u,4u,0u));
 }
}
@compute @workgroup_size(64)
fn compact(@builtin(global_invocation_id) id:vec3<u32>,@builtin(local_invocation_index) lane:u32,@builtin(workgroup_id) group:vec3<u32>){
 let count=u32(p.rect.z*p.rect.w);var code=0u;if id.x<count{code=proposals[id.x];}
 let occupied=select(0u,1u,code!=0u);scan[lane]=occupied;workgroupBarrier();
 // Inclusive scan: read previous iteration before any lane writes the next one.
 for(var span=1u;span<64u;span*=2u){
  var previous=0u;if lane>=span{previous=scan[lane-span];}workgroupBarrier();
  scan[lane]+=previous;workgroupBarrier();
 }
 if occupied==0u{return;}
 let at=groups[group.x]+scan[lane]-1u;if at>=p.step.z-1u{return;}
 let c=position(id.x);let dx=select(-1.0,1.0,(code&2048u)!=0u);
 events.values[at]=Particle(vec4<f32>(vec2<f32>(c),dx,0),vec4<u32>(code&255u,id.x+1u,(code>>8u)&3u,0u));
}
