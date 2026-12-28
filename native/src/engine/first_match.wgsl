// Repair the cached first true predicate after a nonempty closed interval of predicates changes.
// replacement is the first true row in the changed interval, or -1.
// Result: (resolved head, -1), or (-1, first row that still needs a scan).
fn repair_first_match(previous:i32, changed:vec2<i32>, replacement:i32)->vec2<i32> {
    if previous>=0&&previous<changed.x {return vec2<i32>(previous,-1);}
    if replacement>=0 {return vec2<i32>(replacement,-1);}
    if previous>=changed.x&&previous<=changed.y {return vec2<i32>(-1,changed.y+1);}
    return vec2<i32>(previous,-1);
}

// One workgroup owns one sequence. All lanes enter begin; enabled groups enter end.
// Adapters supply the predicate and distribute monotonically increasing rows.
var<workgroup> first_match_best:atomic<i32>;
var<workgroup> first_match_enabled:u32;
fn begin_first_match(lane:u32,end:i32,enabled:u32)->u32 {
    if lane==0u {atomicStore(&first_match_best,end);first_match_enabled=enabled;}
    // A uniform result lets a wholly disabled group skip the terminal barrier.
    return workgroupUniformLoad(&first_match_enabled);
}
fn first_match_bound()->i32 {return atomicLoad(&first_match_best);}
fn offer_first_match(row:i32) {atomicMin(&first_match_best,row);}
fn end_first_match(end:i32)->i32 {
    workgroupBarrier();
    let row=atomicLoad(&first_match_best);
    return select(row,-1,row==end);
}
