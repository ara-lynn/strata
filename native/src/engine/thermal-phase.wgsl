// Relative carrier enthalpy. Quantity is mass in caller-defined integer units.
fn phase_temperature(q:f32,m:f32,is_solid:bool,curve:vec4<f32>)->f32 {
    if is_solid {
        if q>m*curve.w {return curve.x+(q-m*curve.w)/max(m*curve.z,0.000001);}
        return curve.x+min(q,0.0)/max(m*curve.y,0.000001);
    }
    if q< -m*curve.w {return curve.x+(q+m*curve.w)/max(m*curve.y,0.000001);}
    return curve.x+max(q,0.0)/max(m*curve.z,0.000001);
}
fn phase_contact_energy(qa:f32,ma:f32,sa:bool,qb:f32,mb:f32,sb:bool,k:f32,dt:f32,curve:vec4<f32>)->f32 {
    let difference=phase_temperature(qb,mb,sb,curve)-phase_temperature(qa,ma,sa,curve);
    let bound=abs(difference)*min(ma,mb)*min(curve.y,curve.z)*0.25;
    return clamp(difference*k*dt,-bound,bound);
}
fn phase_target_energy(t:f32,m:f32,is_solid:bool,curve:vec4<f32>)->f32 {
    var h=m*curve.y*(t-curve.x);
    if t>=curve.x {h=m*(curve.w+curve.z*(t-curve.x));}
    return h-select(m*curve.w,0.0,is_solid);
}
fn phase_source_energy(q:f32,m:f32,is_solid:bool,target_k:f32,conductance:f32,dt:f32,curve:vec4<f32>)->f32 {
    let temperature=phase_temperature(q,m,is_solid,curve);
    let budget=phase_target_energy(target_k,m,is_solid,curve)-q;
    let requested=(target_k-temperature)*conductance*m*dt;
    return clamp(requested,min(budget,0.0),max(budget,0.0));
}
fn phase_transition(q:f32,m:f32,is_solid:bool,curve:vec4<f32>)->i32 {
    if is_solid&&q>=m*curve.w{return 1;}
    if !is_solid&&q<= -m*curve.w{return -1;}
    return 0;
}
