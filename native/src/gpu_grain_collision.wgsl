const FIELD:u32=1048576u;
struct Params {grid:vec4<i32>,info:vec4<u32>};
@group(0) @binding(0) var atlas:texture_2d<u32>;
@group(0) @binding(1) var<storage,read> mask:array<u32>;
@group(0) @binding(2) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(3) var<storage,read_write> grid:array<u32>;
@group(0) @binding(4) var<uniform> p:Params;
@group(0) @binding(5) var<storage,read> solid:array<u32>;
@group(0) @binding(6) var<storage,read> water:array<u32>;
@compute @workgroup_size(8,8)
fn collision(@builtin(global_invocation_id) id:vec3<u32>){
 if any(id.xy>=vec2<u32>(p.grid.zw)){return;}
 let at=p.grid.xy+vec2<i32>(id.xy);let output=id.y*u32(p.grid.z)+id.x;
 if any(at<vec2<i32>(0))||at.x>=16384||at.y>=5120{grid[output]=4294967295u;return;}
 let chunk=at/128;let slot=(chunk.y%8)*8+chunk.x%8;let tag=tags[u32(slot)];
 if tag.z!=1||any(tag.xy!=chunk){grid[output]=4294967295u;return;}
 let local=at%128;let index=u32(slot)*16384u+u32(local.y*128+local.x);var material=textureLoad(atlas,at%1024,0).r;
 let phase=water[FIELD*6u+index];
 if (phase&65535u)>0u{material=solid[256];}else if (phase&131072u)!=0u&&material==solid[256]{material=0u;}
 grid[output]=select(0u,material,solid[material]!=0u);
 // A body overlapping terrain must never hide the terrain from filtered CCD.
 if grid[output]==0u&&mask[u32(slot)*16384u+u32(local.y*128+local.x)]!=0u{grid[output]=254u;}
}
