struct Particle {motion:vec4<f32>,identity:vec4<u32>};
struct Material {dynamics:vec4<f32>,contact:vec4<f32>};
struct Params {grid:vec4<i32>,info:vec4<u32>};
@group(0) @binding(0) var<storage,read_write> particles:array<Particle>;
@group(0) @binding(1) var<storage,read> cells:array<u32>;
@group(0) @binding(2) var<storage,read> materials:array<Material>;
@group(0) @binding(3) var<uniform> p:Params;
fn inside(c:vec2<i32>)->bool {return all(c>=p.grid.xy)&&all(c<p.grid.xy+p.grid.zw);}
fn cell(c:vec2<i32>)->u32 {if !inside(c){return 0u;}let local=c-p.grid.xy;return cells[u32(local.y*p.grid.z+local.x)];}
fn known(c:vec2<i32>)->bool {if !inside(c){return false;}return cell(c)<256u;}
struct Hit {point:vec2<f32>,normal:vec2<f32>,material:u32,flags:u32};
fn trace_cell(c:vec2<i32>,ignored:u32,box:vec4<f32>)->u32 {
 let value=cell(c);let center=vec2<f32>(c)+0.5;
 if ignored!=0u&&value==ignored&&all(center>=box.xy)&&all(center<=box.zw){return 0u;}
 return value;
}
fn trace_filtered(start_pos:vec2<f32>,end_pos:vec2<f32>,ignored:u32,box:vec4<f32>)->Hit {
 var c=vec2<i32>(floor(start_pos));let end=vec2<i32>(floor(end_pos));
 if !known(c){return Hit(start_pos,vec2<f32>(0),0u,4u);}
 let initial=trace_cell(c,ignored,box);if initial!=0u{return Hit(start_pos,vec2<f32>(0),initial,2u);}
 let delta=end_pos-start_pos;let direction=vec2<i32>(sign(delta));
 let interval=vec2<f32>(1.0)/max(abs(delta),vec2<f32>(1e-20));
 let boundary=vec2<f32>(c)+select(vec2<f32>(0),vec2<f32>(1),direction>vec2<i32>(0));
 var next=select((boundary-start_pos)/select(delta,vec2<f32>(1),delta==vec2<f32>(0)),vec2<f32>(1e30),direction==vec2<i32>(0));
 let limit=u32(abs(end.x-c.x)+abs(end.y-c.y))+2u;
 for(var n=0u;n<limit;n++) {
  let t=min(next.x,next.y);if t>1.0{break;}
  let point=start_pos+delta*t;
  if abs(next.x-next.y)<=1e-5 {
   let x=c+vec2<i32>(direction.x,0);let y=c+vec2<i32>(0,direction.y);
   if !known(x)||!known(y){return Hit(point,vec2<f32>(0),0u,4u);}
   if trace_cell(x,ignored,box)!=0u{return Hit(point,vec2<f32>(-f32(direction.x),0),cell(x),1u);}
   if trace_cell(y,ignored,box)!=0u{return Hit(point,vec2<f32>(0,-f32(direction.y)),cell(y),1u);}
   c+=direction;next+=interval;
   if !known(c){return Hit(point,vec2<f32>(0),0u,4u);}
   if trace_cell(c,ignored,box)!=0u{return Hit(point,normalize(-vec2<f32>(direction)),cell(c),1u);}
  }else {
   let axis=select(0u,1u,next.y<next.x);c[axis]+=direction[axis];next[axis]+=interval[axis];
   if !known(c){return Hit(point,vec2<f32>(0),0u,4u);}
   var normal=vec2<f32>(0);normal[axis]=-f32(direction[axis]);
   if trace_cell(c,ignored,box)!=0u{return Hit(point,normal,cell(c),1u);}
  }
 }
 return Hit(end_pos,vec2<f32>(0),0u,0u);
}
fn trace(start_pos:vec2<f32>,end_pos:vec2<f32>)->Hit {return trace_filtered(start_pos,end_pos,0u,vec4<f32>(0));}
fn flight_velocity(a:Particle)->vec2<f32> {
 let m=materials[a.identity.x];let dt=1.0/60.0;
 var v=clamp((a.motion.zw+m.dynamics.xy*dt)*exp(-select(vec2<f32>(m.contact.x),vec2<f32>(m.contact.x,0.0),(p.info.y&1u)!=0u)*dt),-m.dynamics.zw,m.dynamics.zw);
 if (p.info.y&2u)!=0u {v=vec2<f32>(clamp((a.motion.z+m.dynamics.x*dt)*exp(-m.contact.x*dt),-m.dynamics.z,m.dynamics.z),clamp(a.motion.w+m.dynamics.y*dt,-m.dynamics.z,m.dynamics.w));}
 return v;
}
fn integrate(input:Particle)->Particle {
 var a=input;let m=materials[a.identity.x];let dt=1.0/60.0;
 if !known(vec2<i32>(floor(a.motion.xy))){a.identity.z=4u;return a;}
 if cell(vec2<i32>(floor(a.motion.xy)))!=0u {a.identity.z=2u;return a;}
 var v=flight_velocity(a);
 var position=a.motion.xy;var remaining=dt;var flags=0u;var blocked=false;
 for(var contact=0u;contact<3u;contact++) {
  let movement=v*remaining;let hit=trace(position,position+movement);flags=flags|hit.flags;
  if hit.flags==0u {position=hit.point;break;}
  if hit.flags!=1u {blocked=true;break;}
  let fraction=clamp(length(hit.point-position)/max(length(movement),1e-20),0.0,1.0);
  let normal_speed=dot(v,hit.normal);
  if normal_speed<0.0 {v-=hit.normal*(1.0+m.contact.y)*normal_speed;}
  let tangent=vec2<f32>(-hit.normal.y,hit.normal.x);let speed=dot(v,tangent);
  let mu=min(m.contact.z,materials[hit.material].contact.z);
  let change=min(abs(speed),mu*abs(dot(m.dynamics.xy,hit.normal))*dt);
  v-=tangent*sign(speed)*change;
  if length(v)<0.5 {v=vec2<f32>(0);}
  let epsilon=max(0.002,max(abs(hit.point.x),abs(hit.point.y))*0.00000023841858);
  position=hit.point+hit.normal*epsilon-movement/max(length(movement),1e-20)*epsilon;remaining*=1.0-fraction;
  if remaining<=1e-6 {break;}
 }
 if !blocked {if inside(vec2<i32>(floor(position)))&&cell(vec2<i32>(floor(position)))==0u {a.motion=vec4<f32>(position,v);}else{flags=flags|2u;}}
 a.identity.z=flags;return a;
}

@compute @workgroup_size(64)
fn step(@builtin(global_invocation_id) id:vec3<u32>){if id.x<p.info.x{particles[id.x]=integrate(particles[id.x]);}}
