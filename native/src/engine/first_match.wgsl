// Repair the cached first true predicate after a nonempty closed interval of predicates changes.
// replacement is the first true row in the changed interval, or -1.
// Result: (resolved head, -1), or (-1, first row that still needs a scan).
fn repair_first_match(previous:i32, changed:vec2<i32>, replacement:i32)->vec2<i32> {
    if previous>=0&&previous<changed.x {return vec2<i32>(previous,-1);}
    if replacement>=0 {return vec2<i32>(replacement,-1);}
    if previous>=changed.x&&previous<=changed.y {return vec2<i32>(-1,changed.y+1);}
    return vec2<i32>(previous,-1);
}
