// Exact zero/nonzero reduction for a tagged, chunk-tiled multi-plane grid.
// No epsilon: even a single nonzero bit keeps the dependent kernels active.
struct Params {
    rect:vec4<i32>,
    grid:vec4<u32>, // chunk side, slots per axis, plane stride, component count
    bounds:vec4<i32>,
};
@group(0) @binding(0) var<storage,read> data:array<u32>;
@group(0) @binding(1) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(2) var<uniform> p:Params;
@group(0) @binding(3) var<storage,read_write> output:array<atomic<u32>>;
var<workgroup> occupied:atomic<u32>;
var<workgroup> stop:u32;
@compute @workgroup_size(8,8)
fn scan(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_id) local:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    if lane==0u {atomicStore(&occupied,0u);stop=atomicLoad(&output[u32(p.bounds.z)]);}workgroupBarrier();
    // Center-first ordering usually establishes a positive witness early in wet
    // views; later groups can skip reads. Empty views still inspect every cell.
    let count=(p.rect.zw-p.rect.xy+vec2<i32>(7))/8;let g=vec2<i32>(group.xy);
    let mapped=count/2+select(-(g+vec2<i32>(1))/2,g/2,(g&vec2<i32>(1))==vec2<i32>(0));
    let q=p.rect.xy+mapped*8+vec2<i32>(local.xy);
    if stop==0u&&all(q<p.rect.zw)&&all(q>=vec2<i32>(0))&&all(q<p.bounds.xy) {
        let chunk=q/i32(p.grid.x);let local=q%i32(p.grid.x);
        let s=vec2<u32>(chunk)%p.grid.y;let slot=s.y*p.grid.y+s.x;
        let tag=tags[slot];
        if tag.z!=0&&all(tag.xy==chunk) {
            let at=slot*p.grid.x*p.grid.x+u32(local.y)*p.grid.x+u32(local.x);
            for(var c=0u;c<p.grid.w;c++) {
                if data[c*p.grid.z+at]!=0u {atomicStore(&occupied,1u);break;}
            }
        }
    }
    workgroupBarrier();
    if lane==0u&&atomicLoad(&occupied)!=0u {atomicOr(&output[u32(p.bounds.z)],1u);}
}
