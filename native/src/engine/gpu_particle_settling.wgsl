// Generic static-surface settling. The caller supplies repose and retention;
// dynamic contacts and unsupported profiles remain an explicit handoff.
struct Settling {retention:f32,depth:u32,enabled:u32,reserved:u32};
@group(0) @binding(6) var<storage,read> settling:array<Settling>;
@group(0) @binding(7) var<storage,read_write> claims:array<atomic<u32>>;
fn site(c:vec2<i32>)->u32 {let local=c-p.grid.xy;return u32(local.y*p.grid.z+local.x);}
fn empty_site(c:vec2<i32>)->bool {return known(c)&&cell(c)==0u;}
fn repose_side(c:vec2<i32>,side:i32,depth:u32)->bool {
 for(var d=0u;d<=depth;d++){if !empty_site(c+vec2<i32>(side,i32(d))){return false;}}
 return true;
}
fn static_settle(input:Particle)->Particle {
 var a=input;let c=vec2<i32>(floor(a.motion.xy));let s=settling[a.identity.x];
 if s.enabled==0u{return a;}
 // Surface velocity/elastic bodies need the existing CPU contact solver.
 for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
  if cell(c+vec2<i32>(x,y))==commands.counts.z{return a;}
 }}
 a.identity.z=0u;
 if !known(c+vec2<i32>(0,1)) {a.identity.z=4u;return a;}
 if cell(c+vec2<i32>(0,1))==0u||a.motion.w<0.0{return a;}
 a.motion.z*=s.retention;
 let first=select(-1,1,(a.identity.y&1u)==0u);
 let side=select(first,i32(sign(a.motion.z)),abs(a.motion.z)>1.0);
 if repose_side(c,side,s.depth){a.motion.z+=f32(side)*100.0/60.0;a.motion.w=8.0;return a;}
 if repose_side(c,-side,s.depth){a.motion.z-=f32(side)*100.0/60.0;a.motion.w=8.0;return a;}
 if abs(a.motion.z)<8.0 {
  // A complete occupied pixel must be supported. No ranked CPU search is needed.
  a.motion=vec4<f32>(vec2<f32>(c)+0.5,0.0,0.0);a.identity.z=8u;
  // Zero-cleared grid; the smallest live ticket wins independently of scheduling.
  atomicMax(&claims[site(c)],~a.identity.y);
 }
 return a;
}
