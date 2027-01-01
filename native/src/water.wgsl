// Integer volume: exactly 4096 units per cell. Every exchange is a subtraction
// from one cell and the identical addition to its partner. Disjoint pairs and
// separate passes avoid atomics, races and the checkerboard update artefact.
struct Params { rect:vec4<i32>, mode:vec4<u32>, extra:vec4<u32>, actor:vec4<f32>,flow:vec4<f32>, thermal:vec4<u32>,curve:vec4<f32>,reserved:vec4<f32> };
@group(0) @binding(0) var<storage,read_write> water:array<u32>;
@group(0) @binding(1) var materials:texture_2d<u32>;
@group(0) @binding(2) var<uniform> p:Params;
@group(0) @binding(3) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(4) var<storage,read> support:array<u32>;
@group(0) @binding(5) var<storage,read> pours:array<vec4<i32>>;
@group(0) @binding(6) var<storage,read_write> dynamic_mask:array<atomic<u32>>;
@group(0) @binding(7) var<storage,read> rigids:array<Rigid>;
@group(0) @binding(8) var<storage,read_write> hydro:array<vec4<f32>>;
@group(0) @binding(10) var local_flow:texture_2d<f32>;
@group(0) @binding(11) var local_field:texture_2d<f32>;
const UNIT:u32=4096u;
const MAX_PRESSURE:u32=UNIT*8u;
fn slot(pos:vec2<i32>)->u32 {let c=(pos/128)%8;return u32(c.y*8+c.x);}
fn index(pos:vec2<i32>)->u32 {let local=pos%128;return slot(pos)*16384u+u32(local.y*128+local.x);}
fn valid(pos:vec2<i32>)->bool {
    if any(pos<vec2<i32>(0))||pos.x>=16384||pos.y>=5120{return false;}
    let tag=tags[slot(pos)];return tag.z==1&&all(tag.xy==pos/128);
}
fn solid(pos:vec2<i32>)->bool {
 let mat=textureLoad(materials,pos%1024,0).r;
 if p.thermal.y!=0u {let state=water[FIELD*6u+index(pos)];
  if (state&65535u)>0u{return true;}
  if (state&131072u)!=0u&&mat==p.thermal.x{return atomicLoad(&dynamic_mask[index(pos)])!=0u;}
 }
 return mat!=0u||atomicLoad(&dynamic_mask[index(pos)])!=0u;
}
fn liquid(pos:vec2<i32>)->f32 {if !valid(pos){return 0.0;}return min(1.0,f32(water[index(pos)])/f32(UNIT));}
const FIELD:u32=1048576u;
fn idle_region()->bool {return (p.extra.z&16u)!=0u&&support[FIELD*5u]==0u;}
fn velocity(i:u32)->vec2<f32>{return vec2<f32>(bitcast<f32>(water[FIELD+i]),bitcast<f32>(water[FIELD*2u+i]));}
fn old_velocity(pos:vec2<i32>)->vec2<f32>{if !valid(pos){return vec2<f32>(0);}let i=index(pos);return vec2<f32>(bitcast<f32>(support[FIELD+i]),bitcast<f32>(support[FIELD*2u+i]));}
fn transport_momentum(ia:u32,ib:u32,va:u32,vb:u32,transfer:i32){
 if (p.extra.z&256u)!=0u&&transfer!=0i {
  let ta=water[FIELD*6u+ia];let tb=water[FIELD*6u+ib];
  if transfer>0i {if vb==0u||u32(transfer)>=vb {water[FIELD*6u+ib]=(tb&16777215u)|(ta&4278190080u);}if u32(transfer)>=va{water[FIELD*6u+ia]=ta&16777215u;}}
  else {if va==0u||u32(-transfer)>=va {water[FIELD*6u+ia]=(ta&16777215u)|(tb&4278190080u);}if u32(-transfer)>=vb{water[FIELD*6u+ib]=tb&16777215u;}}
 }

 if p.thermal.y!=0u&&transfer!=0i {
  let qa=bitcast<f32>(water[FIELD*5u+ia]);let qb=bitcast<f32>(water[FIELD*5u+ib]);
  if qa!=0.0||qb!=0.0 {
   var heat=qa*f32(transfer)/max(1.0,f32(va));
   if transfer<0i {heat=qb*f32(transfer)/max(1.0,f32(vb));}
   water[FIELD*5u+ia]=bitcast<u32>(qa-heat);water[FIELD*5u+ib]=bitcast<u32>(qb+heat);
  }
 }
 if transfer>0{let amount=f32(transfer);let v=(velocity(ib)*f32(vb)+velocity(ia)*amount)/max(1.0,f32(vb)+amount);water[FIELD+ib]=bitcast<u32>(v.x);water[FIELD*2u+ib]=bitcast<u32>(v.y);}
 else if transfer<0{let amount=f32(-transfer);let v=(velocity(ia)*f32(va)+velocity(ib)*amount)/max(1.0,f32(va)+amount);water[FIELD+ia]=bitcast<u32>(v.x);water[FIELD*2u+ia]=bitcast<u32>(v.y);}
}

// A cold accretion front can nucleate only on existing solid contact.
fn freezing_front(pos:vec2<i32>)->bool {
 let offsets=array<vec2<i32>,4>(vec2<i32>(1,0),vec2<i32>(-1,0),vec2<i32>(0,1),vec2<i32>(0,-1));
 for(var n=0u;n<4u;n++){let at=pos+offsets[n];if !valid(at){continue;}
  if textureLoad(materials,at%1024,0).r!=0u||(atomicLoad(&dynamic_mask[index(at)])&2u)!=0u{return true;}
 }return false;
}
// The phase carrier owns exactly the removed integer volume. A full event queue
// postpones a transition, retaining its energy and quantity for a later tick.
@compute @workgroup_size(64)
fn thermal_ack(@builtin(global_invocation_id) id:vec3<u32>) {
 if id.x>=u32(p.reserved.z){return;}
 let ack=pours[u32(p.reserved.w)+id.x];if !valid(ack.xy){return;}
 let i=index(ack.xy);water[FIELD*6u+i]=(water[FIELD*6u+i]&4278190080u)|u32(ack.z);
 if ack.w!=0 {water[FIELD*5u+i]=0u;}
}
@compute @workgroup_size(8,8)
fn thermal_step(@builtin(global_invocation_id) id:vec3<u32>) {
 let pos=p.rect.xy+vec2<i32>(id.xy);if any(pos>=p.rect.zw)||!valid(pos){return;}
 let i=index(pos);let mat=textureLoad(materials,pos%1024,0).r;
 var phase_tag=water[FIELD*6u+i];var q=bitcast<f32>(water[FIELD*5u+i]);
 if (phase_tag&65536u)!=0u {
  if ((phase_tag&65535u)>0u&&mat==p.thermal.x)||((phase_tag&131072u)!=0u&&mat==0u) {phase_tag=phase_tag& ~65536u;}
 } else if (phase_tag&65535u)>0u&&mat!=p.thermal.x {
  // The CPU's destruction system took ownership of the detached material.
  phase_tag=phase_tag&4278190080u;q=0.0;
 }
 if (phase_tag&131072u)!=0u&&mat==0u {phase_tag=phase_tag&4278190080u;}
 let is_ice=(phase_tag&65535u)>0u||(mat==p.thermal.x&&(phase_tag&131072u)==0u);
 var quantity=water[i];if is_ice {quantity=phase_tag&65535u;if quantity==0u{quantity=UNIT;}}
 if quantity==0u {water[FIELD*5u+i]=0u;water[FIELD*6u+i]=0u;return;}
 if !is_ice&&mat!=0u&&(phase_tag&131072u)==0u{return;}
 let mass=f32(quantity)/f32(UNIT)*p.reserved.x;
 if p.thermal.w>0u {
  let tile=id.xy/16u;let header=pours[p.thermal.z+256u+tile.y*32u+tile.x];
  for(var n=0u;n<u32(header.y);n++) {
   let at=u32(header.x)+n;let source=u32(pours[p.thermal.z+1024u+at/4u][at%4u]);
   let a=bitcast<vec4<f32>>(pours[p.thermal.z+source*2u]);
   let b=bitcast<vec4<f32>>(pours[p.thermal.z+source*2u+1u]);
   let d=distance(vec2<f32>(pos)+vec2<f32>(0.5),a.xy);
   if d<a.z {let weight=1.0-d/a.z;
    q+=phase_source_energy(q,mass,is_ice,a.w,b.x*weight,f32(p.extra.y)/60.0,p.curve);
   } else if b.y>a.z && d<b.y && a.w<p.curve.x && freezing_front(pos) {
    let delta=vec2<f32>(pos)+vec2<f32>(0.5)-a.xy;
    let direction=atan2(delta.y,delta.x);
    let crystal=0.5+0.5*pow(abs(cos(direction*3.0)),4.0);
    let weight=(1.0-d/b.y)*crystal;
    q+=phase_source_energy(q,mass,is_ice,a.w,b.z*weight,f32(p.extra.y)/60.0,p.curve);
   }
  }
 }
 q=max(q,select(-mass*p.curve.w-mass*p.curve.y*p.curve.x,-mass*p.curve.y*p.curve.x,is_ice));
 let latent=mass*p.curve.w;
 let transition=phase_transition(q,mass,is_ice,p.curve);
 var next=mat;var changed=false;
 if (phase_tag&65536u)==0u {
  if transition==1&&water[i]+quantity<=MAX_PRESSURE {
   next=0u;changed=true;
  } else if transition== -1&&quantity==UNIT&&atomicLoad(&dynamic_mask[i])==0u {
   let actor=abs(vec2<f32>(pos)+vec2<f32>(0.5)-p.actor.xy);
   if p.extra.w==0u||actor.x>5.0||actor.y>11.0 {next=p.thermal.x;changed=true;}
  }
 }
 if changed {
  let event=atomicAdd(&dynamic_mask[FIELD],1u);
  if event<4096u {
   let at=FIELD+1u+event*4u;
   atomicStore(&dynamic_mask[at],u32(pos.x));atomicStore(&dynamic_mask[at+1u],u32(pos.y));
   atomicStore(&dynamic_mask[at+2u],next);atomicStore(&dynamic_mask[at+3u],mat);
   if next==0u {water[i]+=quantity;phase_tag=(phase_tag&4278190080u)|131072u|65536u;q-=latent;}
   else {water[i]=0u;phase_tag=(phase_tag&4278190080u)|quantity|65536u;q+=latent;}
  }
 } else if is_ice&&(phase_tag&65535u)==0u {phase_tag=(phase_tag&4278190080u)|quantity;}
 water[FIELD*5u+i]=bitcast<u32>(q);water[FIELD*6u+i]=phase_tag;
}

fn thermal_carrier(pos:vec2<i32>)->vec2<u32> {
 let i=index(pos);let mat=textureLoad(materials,pos%1024,0).r;
 let tag=water[FIELD*6u+i];let quantity=tag&65535u;
 if quantity>0u{return vec2<u32>(quantity,1u);}
 if mat==p.thermal.x&&(tag&131072u)==0u{return vec2<u32>(UNIT,1u);}
 if mat==0u||(tag&131072u)!=0u{return vec2<u32>(water[i],0u);}
 return vec2<u32>(0u);
}
@compute @workgroup_size(8,8)
fn thermal_contact(@builtin(global_invocation_id) id:vec3<u32>) {
 let vertical=p.mode.x==0u;var offset=vec2<i32>(id.xy);
 let lane=select(offset.x,offset.y,vertical);let mapped=lane*2+i32(p.mode.z);
 if vertical {offset.y=mapped;}else{offset.x=mapped;}
 let a=p.rect.xy+offset;let b=a+select(vec2<i32>(1,0),vec2<i32>(0,1),vertical);
 if any(b>=p.rect.zw)||!valid(a)||!valid(b){return;}
 let ia=index(a);let ib=index(b);let qa=bitcast<f32>(water[FIELD*5u+ia]);let qb=bitcast<f32>(water[FIELD*5u+ib]);
 if qa==0.0&&qb==0.0{return;}
 let ca=thermal_carrier(a);let cb=thermal_carrier(b);if ca.x==0u||cb.x==0u{return;}
 let scale=p.reserved.x/f32(UNIT);
 let heat=phase_contact_energy(qa,f32(ca.x)*scale,ca.y!=0u,qb,f32(cb.x)*scale,cb.y!=0u,p.reserved.y,f32(p.extra.y)/60.0,p.curve);
 water[FIELD*5u+ia]=bitcast<u32>(qa+heat);water[FIELD*5u+ib]=bitcast<u32>(qb-heat);
 // Consolidate supercooled subcells at a contact instead of leaving a liquid
 // seam between the grown pixel and the solid. Disjoint pairs preserve volume/Q.
 if ca.y==0u&&cb.y==0u&&!solid(a)&&!solid(b) {
  let va=water[ia];let vb=water[ib];var transfer=0i;
  let cold_a=qa+heat< -p.curve.w*f32(va)*scale*0.2;
  let cold_b=qb-heat< -p.curve.w*f32(vb)*scale*0.2;
  if va<UNIT&&cold_a&&freezing_front(a) && (!cold_b||va>=vb||!freezing_front(b)) {
   transfer=-i32(min(UNIT-va,vb));
  }else if vb<UNIT&&cold_b&&freezing_front(b) {transfer=i32(min(UNIT-vb,va));}
  if transfer!=0i {transport_momentum(ia,ib,va,vb,transfer);water[ia]=u32(i32(va)-transfer);water[ib]=u32(i32(vb)+transfer);}
 }

}
// One invocation owns one velocity pair. Integer volume and wave fields are untouched.
@compute @workgroup_size(8,8)
fn flow_drive(@builtin(global_invocation_id) id:vec3<u32>) {
    let pos=p.rect.xy+vec2<i32>(id.xy);
    if any(pos>=p.rect.zw)||!valid(pos){return;}
    let ii=index(pos);if water[ii]==0u||solid(pos){return;}
    let origin=vec2<i32>(p.flow.xy);
    if any(pos<origin)||any(pos>=origin+vec2<i32>(512)){return;}
    let v=velocity(ii);
    var next=v;
    if (p.extra.z&8u)!=0u {
        let basis=textureLoad(local_field,pos&vec2<i32>(511),0);
        next=clamp(next+field_acceleration(basis,p.flow.w)/60.0,vec2<f32>(-240),vec2<f32>(240));
    }
    if p.flow.z>0.0 {
        let field=textureLoad(local_flow,pos&vec2<i32>(511),0);
        next+=flow_delta_velocity(next,field.xyz,p.flow.z/60.0,240.0);
    }
    if any(next!=v) {water[FIELD+ii]=bitcast<u32>(next.x);water[FIELD*2u+ii]=bitcast<u32>(next.y);}
}
@compute @workgroup_size(8,8)
fn stamp(@builtin(global_invocation_id) id:vec3<u32>) {
    let pos=p.rect.xy+vec2<i32>(id.xy);if any(pos>=p.rect.zw)||!valid(pos){return;}
    let ii=index(pos);var occupied=0u;var kick=vec2<f32>(0);
    var v=old_velocity(pos)*0.68+(old_velocity(pos+vec2<i32>(1,0))+old_velocity(pos-vec2<i32>(1,0))+old_velocity(pos+vec2<i32>(0,1))+old_velocity(pos-vec2<i32>(0,1)))*0.065;

    if p.extra.x>0u {
    let tile=id.xy/32u;let header=(tile.y*16u+tile.x)*2u;
    let full=(p.extra.z&2u)!=0u;
    let start=u32(pours[64u+header/4u][header%4u]);
    let count=select(u32(pours[64u+(header+1u)/4u][(header+1u)%4u]),p.extra.x,full);
    for(var j=0u;j<count;j++){
        var n=j;if !full{let at=start+j;n=u32(pours[64u+at/4u][at%4u]);}
        let b=rigids[n];if rigid_inside(b,vec2<f32>(pos)+vec2<f32>(0.5)){occupied=1u;if b.art.w>0.5&&rigid_material(b,rigid_local(b,vec2<f32>(pos)+vec2<f32>(0.5))+b.shape.xy*0.5)==p.thermal.x {occupied=3u;}if atomicLoad(&dynamic_mask[ii])==0u&&water[ii]>0u&&b.motion.y>60.0&&max(liquid(vec2<i32>(b.pose.xy+vec2<f32>(-b.details.y-9.0,-b.details.z-2.0))),liquid(vec2<i32>(b.pose.xy+vec2<f32>(b.details.y+9.0,-b.details.z-2.0))))<0.1 {let side=select(-1.0,1.0,f32(pos.x)>b.pose.x);let size=min(1.4,sqrt(b.shape.x*b.shape.y)/20.0);let energy=clamp(b.motion.y*size,0.0,260.0);kick=vec2<f32>(side*energy*0.8+b.motion.x*0.3,-energy*1.1);}break;}
    }}atomicStore(&dynamic_mask[ii],occupied);
    if p.extra.y>0u{v=(v+kick)*exp(-f32(p.extra.y)*0.025);if textureLoad(materials,pos%1024,0).r!=0u{v=vec2<f32>(0);}water[FIELD+ii]=bitcast<u32>(v.x);water[FIELD*2u+ii]=bitcast<u32>(v.y);}

}
fn density_liquid(pos:vec2<i32>)->f32 {
    let amount=liquid(pos);if amount<=0.0||(p.extra.z&256u)==0u{return amount;}
    let kind=water[FIELD*6u+index(pos)]>>24u;
    if kind>=64u&&kind<catalog_count{return amount*catalog_density_at(kind)/max(0.0001,material_catalog.options.z);}
    return amount;
}
fn hull_water(pos:vec2<i32>,side:i32)->f32 {
    var wet=density_liquid(pos);if wet>0.9{return wet;}
    // A displaced free surface can leave a short dry wake beside the hull.
    // Sample the connected waterline, stopping at walls and other solid bodies.
    for(var d=1;d<=16;d++) {let q=pos+vec2<i32>(d*side,0);if !valid(q)||solid(q){break;}
        if d==8||d==16 {wet=max(wet,density_liquid(q)*0.8);}
    }return wet;
}
// Velocity is read only from real exterior liquid, never from the evacuated hull.
// xy = density-weighted velocity, z = weight. Stop at walls and other bodies.
fn hull_current(pos:vec2<i32>,side:i32)->vec3<f32> {
    var sum=vec3<f32>(0);
    for(var d=0;d<=16;d++) {
        let q=pos+vec2<i32>(d*side,0);
        if !valid(q)||any(q<p.rect.xy)||any(q>=p.rect.zw)||solid(q){break;}
        if d==0||d==8||d==16 {
            let wet=liquid(q)*select(0.8,1.0,d==0);
            if wet>0.0 {sum+=vec3<f32>(clamp(velocity(index(q)),vec2<f32>(-240),vec2<f32>(240))*wet,wet);}
            if d==0&&wet>0.9{break;}
        }
    }return sum;
}
// At most 64 horizontal sections per body, independent of its pixel area.
fn body_current(b:Rigid,lane:u32)->vec3<f32> {
    let top=i32(floor(b.pose.y-b.details.z))-1;
    let rows=u32(max(0,i32(ceil(b.pose.y+b.details.z))+2-top));
    let count=min(rows,64u);if lane>=count{return vec3<f32>(0);}
    let y=top+i32((f32(lane)+0.5)*f32(rows)/f32(count));
    let a=vec2<i32>(i32(floor(b.pose.x-b.details.y-1.5)),y);
    let c=vec2<i32>(i32(floor(b.pose.x+b.details.y+1.5)),y);
    return hull_current(a,-1)+hull_current(c,1);
}
var<workgroup> hydro_wet_rows:array<f32,2048>;
var<workgroup> hydro_area:array<f32,64>;
var<workgroup> hydro_moment:array<f32,64>;
var<workgroup> hydro_wet:array<u32,64>;
var<workgroup> hydro_current:array<vec3<f32>,64>;
@compute @workgroup_size(64)
fn buoyancy(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let n=group.x;let b=rigids[n];
    let candidate=(p.extra.z&1u)!=0u||(b.motion.w>0.0&&b.details.w<0.5);
    let top=i32(floor(b.pose.y-b.details.z))-1;
    let rows=u32(max(0,i32(ceil(b.pose.y+b.details.z))+2-top));
    var wet_count=0u;
    if candidate {
        for(var row=lane;row<min(rows,2048u);row+=64u){
            let y=top+i32(row);
            let a=vec2<i32>(i32(floor(b.pose.x-b.details.y-1.5)),y);
            let c=vec2<i32>(i32(floor(b.pose.x+b.details.y+1.5)),y);
            let wet=max(hull_water(a,-1),hull_water(c,1));
            hydro_wet_rows[row]=wet;wet_count+=u32(wet>0.0);
        }
    }
    hydro_wet[lane]=wet_count;workgroupBarrier();
    for(var stride=32u;stride>0u;stride/=2u){
        if lane<stride{hydro_wet[lane]+=hydro_wet[lane+stride];}workgroupBarrier();
    }
    var area=0.0;var moment=0.0;
    let nx=u32(ceil(b.shape.x*0.5));let ny=u32(ceil(b.shape.y*0.5));
    if candidate&&(hydro_wet[0]>0u||rows>2048u){
        for(var sample=lane;sample<nx*ny;sample+=64u){
            let xx=sample%nx;let yy=sample/nx;
            let part=min(vec2<f32>(2),b.shape.xy-vec2<f32>(f32(xx*2u),f32(yy*2u)));
            let local=-b.shape.xy*0.5+vec2<f32>(f32(xx*2u),f32(yy*2u))+part*0.5;
            let world=b.pose.xy+vec2<f32>(local.x*b.pose.z-local.y*b.pose.w,local.x*b.pose.w+local.y*b.pose.z);
            let row=i32(floor(world.y))-top;var wet=0.0;
            if row>=0&&row<i32(min(rows,2048u)){wet=hydro_wet_rows[u32(row)];}
            else {let a=vec2<i32>(floor(vec2<f32>(b.pose.x-b.details.y-1.5,world.y)));let c=vec2<i32>(floor(vec2<f32>(b.pose.x+b.details.y+1.5,world.y)));wet=max(hull_water(a,-1),hull_water(c,1));}
            if wet<=0.0||!rigid_inside(b,world){continue;}
            let volume=part.x*part.y*wet;area+=volume;moment+=volume*(world.x-b.pose.x);
        }
    }
    var current=vec3<f32>(0);if candidate&&hydro_wet[0]>0u {current=body_current(b,lane);}
    hydro_current[lane]=current;
    hydro_area[lane]=area;hydro_moment[lane]=moment;workgroupBarrier();
    for(var stride=32u;stride>0u;stride/=2u){
        if lane<stride{hydro_area[lane]+=hydro_area[lane+stride];hydro_moment[lane]+=hydro_moment[lane+stride];hydro_current[lane]+=hydro_current[lane+stride];}workgroupBarrier();
    }
    if lane==0u{let flow=hydro_current[0];hydro[n]=vec4<f32>(hydro_area[0],hydro_moment[0],flow.xy/max(flow.z,0.0001));}
}

fn supported(pos:vec2<i32>)->bool {
    let below=pos+vec2<i32>(0,1);
    if !valid(below){return true;}
    return solid(below)||support[index(below)]>=UNIT/2u;
}
@compute @workgroup_size(8,8)
fn pour(@builtin(global_invocation_id) id:vec3<u32>) {
    let pos=p.rect.xy+vec2<i32>(id.xy);
    if any(pos>=p.rect.zw)||!valid(pos){return;}
    let i=index(pos);var v=water[i];
    for(var n=0u;n<p.mode.w;n++){
        let source=pours[n];let d=pos-source.xy;
        if dot(vec2<f32>(d),vec2<f32>(d))<=f32(source.z*source.z){if source.w<0 {v-=min(v,u32(-source.w));} else if !solid(pos) {let capacity=select(UNIT,MAX_PRESSURE,source.w<=512);v+=min(u32(source.w),capacity-min(capacity,v));}}
    }
    water[i]=v;
    if v==0u&&(p.extra.z&256u)!=0u {water[6u*FIELD+i]&=16777215u;}
}
@compute @workgroup_size(8,8)
fn exchange(@builtin(global_invocation_id) id:vec3<u32>) {
    if idle_region(){return;}
    let vertical=p.mode.x==0u;let stride=i32(p.mode.y);
    var offset=vec2<i32>(id.xy);
    if (p.extra.z&4u)==0u {
        let i=select(offset.x,offset.y,vertical);
        // Strides are powers of two; avoid integer division in every active lane.
        let mapped=i+(i& ~(stride-1))+stride*i32(p.mode.z);
        if vertical{offset.y=mapped;}else{offset.x=mapped;}
    }
    let a=p.rect.xy+offset;
    if any(a>=p.rect.zw)||!valid(a){return;}
    let axis=select(a.x,a.y,vertical);
    // Each invocation owns an exclusive pair, including for wide pressure exchange.
    if (p.extra.z&4u)!=0u&&((axis+stride*i32(p.mode.z))%(stride*2))>=stride{return;}
    let b=a+select(vec2<i32>(stride,0),vec2<i32>(0,stride),vertical);
    if any(b>=p.rect.zw)||!valid(b){return;}
    let ia=index(a);let ib=index(b);let va=water[ia];let vb=water[ib];
    if va==0u&&vb==0u{return;}
    let sa=solid(a);let sb=solid(b);
    if sa&&sb {
        // Expel liquid through the interior of a moving body, upwards to its
        // boundary. Terrain walls remain impermeable, even when touching a body.
        if vertical&&atomicLoad(&dynamic_mask[ia])!=0u&&atomicLoad(&dynamic_mask[ib])!=0u&&textureLoad(materials,a%1024,0).r==0u&&textureLoad(materials,b%1024,0).r==0u {
            let up=min(vb,MAX_PRESSURE-va);transport_momentum(ia,ib,va,vb,-i32(up));water[ia]=va+up;water[ib]=vb-up;
        }return;
    }
    if !vertical {
        if stride>1&&(!supported(a)||!supported(b)){return;}
        for(var d=1;d<stride;d++){
            let q=a+vec2<i32>(d,0);if !valid(q)||solid(q)||!supported(q){return;}
        }
    }
    var transfer=0i;
    if sa {transfer=i32(min(va,MAX_PRESSURE-vb));}
    else if sb {transfer=-i32(min(vb,MAX_PRESSURE-va));}
    else if vertical {
        let total=va+vb;
        let desired=min(total,max(UNIT,total-min(total,MAX_PRESSURE)));
        transfer=i32(desired)-i32(vb);
    }
    else {
        // Wider exchanges level connected pools rapidly. Every intermediate cell
        // must be loaded and open, so pressure never tunnels through a thin wall.
        if va>vb&&supported(a){transfer=i32((va-vb)/2u);}
        else if vb>va&&supported(b){transfer=-i32((vb-va)/2u);}
    }
    if !sa&&!sb {
      let v=(velocity(ia)+velocity(ib))*0.5;
      if vertical&&v.y< -3.0{transfer=-min(i32(vb),i32(min(f32(MAX_PRESSURE-va),-v.y*4096.0/240.0)));}
      if !vertical{let wave=clamp(length(v)/4.0,0.0,1.0);transfer=i32(f32(transfer)*mix(1.0,0.005,wave));if stride==1{transfer+=i32(v.x*4096.0/240.0);}}
      transfer=clamp(transfer,-i32(min(vb,MAX_PRESSURE-va)),i32(min(va,MAX_PRESSURE-vb)));
    }
    // CFL-limited falling flow leaves a continuous tail instead of emptying
    // alternating rows completely on each disjoint-pair pass.
    if vertical&&!sa&&!sb&&transfer>0&&vb<UNIT {
        transfer=min(transfer,i32((va*4u+4u)/5u));
    }
    transport_momentum(ia,ib,va,vb,transfer);
    water[ia]=u32(i32(va)-transfer);water[ib]=u32(i32(vb)+transfer);
}

// Extra fields are a transient free-surface displacement and its velocity.
// Integer liquid volume remains solely in field 0 and is never created here.
const IMPACT_BASE:u32=256u;
const SPLASH_BASE:u32=513u;
const SPLASH_COUNT:u32=6168u;
fn splash_random(seed:u32)->f32 {
    var n=seed*747796405u+2891336453u;n=((n>>((n>>28u)+4u))^n)*277803737u;
    return f32((n>>22u)^n)/4294967295.0;
}
@compute @workgroup_size(64)
fn splash_step(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=SPLASH_COUNT{return;}
    let slot=SPLASH_BASE+id.x*2u;var state=hydro[slot];var motion=hydro[slot+1u];
    if state.z<=0.0{return;}
    let dt=f32(p.extra.y)/60.0;state.z-=dt;
    motion=vec4<f32>(motion.xy*exp(-dt*0.45),motion.zw);motion.y+=280.0*dt;
    let delta=motion.xy*dt;let steps=u32(clamp(ceil(length(delta)),1.0,32.0));
    for(var j=1u;j<=steps;j++){
        let q=vec2<i32>(floor(state.xy+delta*f32(j)/f32(steps)));
        if !valid(q)||solid(q)||liquid(q)>0.2 {state.z=0.0;break;}
    }
    state=vec4<f32>(state.xy+delta,state.zw);hydro[slot]=state;hydro[slot+1u]=motion;
}
fn old_liquid(pos:vec2<i32>)->f32 {
    if !valid(pos){return 0.0;}
    // This kernel runs before any volume mutation. The live volume is exactly
    // the entry snapshot, including large hulls outside the simulated rectangle.
    if (p.extra.z&64u)!=0u {return min(1.0,f32(water[index(pos)])/4096.0);}
    return min(1.0,f32(support[index(pos)])/4096.0);
}
@compute @workgroup_size(64)
fn impact_sources(@builtin(global_invocation_id) id:vec3<u32>) {
    let n=id.x;if n>p.extra.x{return;}
    hydro[IMPACT_BASE+n]=vec4<f32>(0);
    var centre=p.actor.xy;var half=vec2<f32>(4,9.5);var motion=p.actor.zw;var mass=70.0;
    if n<p.extra.x {
        let b=rigids[n];
        if b.motion.w<=0.0||b.details.w>0.5{return;}
        centre=b.pose.xy;half=b.details.yz;motion=b.motion.xy;mass=b.motion.w;
    }else if (p.extra.w&1u)==0u{return;}
    let rising=motion.y<0.0;
    if (!rising&&motion.y<45.0)||(rising&&motion.y> -35.0){return;}
    let bottom=centre.y+half.y;let top=centre.y-half.y;
    let delta=motion.y*f32(p.extra.y)/60.0;
    let previous=bottom-delta;let previous_top=top-delta;
    let starting_jump=n==p.extra.x&&(p.extra.w&2u)!=0u;
    var found=false;var surface_y=bottom;
    // Read just outside the displaced hull, so an object's dry interior cannot
    // hide the waterline. The actual dry-to-wet crossing emits one impulse.
    for(var side=-1;side<=1;side++) {
        let x=i32(floor(centre.x+f32(side)*(half.x+2.0)));
        let low=i32(floor(select(previous,top,rising)))-1;
        let high=i32(ceil(select(bottom,previous,rising)))+1;
        for(var y=low;y<=high;y++) {
            let q=vec2<i32>(x,y);
            if !valid(q)||textureLoad(materials,q%1024,0).r!=0u{continue;}
            let fill=old_liquid(q);
            if fill<0.2||old_liquid(q-vec2<i32>(0,1))>0.2||old_liquid(q+vec2<i32>(0,2))<0.6{continue;}
            let line=f32(y)+1.0-fill;
            let enters=!rising&&previous<=line&&bottom>line;
            let leaves=rising&&((top<=line&&previous_top>line)||(bottom<=line&&previous>line));
            let pushes=starting_jump&&top<line&&bottom>line;
            if enters||leaves||pushes {surface_y=line;found=true;break;}
        }
        if found{break;}
    }
    if found {
        let gain=select(select(1.6,4.0,n<p.extra.x),1.0,rising);
        let size=clamp(pow(half.x/8.0,0.3),0.75,1.7);
        let energy=clamp(abs(motion.y)/100.0*clamp(sqrt(mass/70.0),0.45,2.0)*gain*size,0.3,7.0);
        hydro[IMPACT_BASE+n]=vec4<f32>(centre.x,surface_y,energy,clamp(half.x+3.0,6.0,24.0)*select(1.0,-1.0,rising));
        if !rising {
            let count=u32(clamp(8.0+energy*3.0,10.0,24.0));
            let seed=u32(max(0.0,centre.x))*317u+u32(max(0.0,surface_y))*911u;
            for(var j=0u;j<count;j++){
                let slot=SPLASH_BASE+(n*24u+j)*2u;
                let r=splash_random(seed+j*17u);let t=splash_random(seed+j*53u+1u);
                let side=select(-1.0,1.0,j%2u==0u);
                let origin=vec2<f32>(centre.x+side*(half.x+1.5+r*3.0),surface_y-1.5-t*1.5);
                let q=vec2<i32>(floor(origin));
                if !valid(q)||solid(q){continue;}
                let speed=clamp(sqrt(energy)*54.0,40.0,150.0);
                hydro[slot]=vec4<f32>(origin,0.85+t*0.25,select(1.0,2.0,j<4u&&energy>2.0));
                hydro[slot+1u]=vec4<f32>(side*speed*(0.25+r*0.5)+motion.x*0.2,-speed*(0.6+t*0.65),0,0);
            }
        }
    }
}
fn free_surface_reference(pos:vec2<i32>)->bool {
    if !valid(pos)||!valid(pos-vec2<i32>(0,1))||solid(pos)||solid(pos-vec2<i32>(0,1)){return false;}
    return liquid(pos)>=0.2&&liquid(pos-vec2<i32>(0,1))<0.2&&liquid(pos+vec2<i32>(0,2))>0.6;
}
fn free_surface(pos:vec2<i32>)->bool {
    if (p.extra.z&128u)!=0u{return free_surface_reference(pos);}
    let above=pos-vec2<i32>(0,1);let below=pos+vec2<i32>(0,2);
    if !valid(pos)||!valid(above)||solid(pos)||solid(above){return false;}
    // Exactly the existing >=0.2, <0.2 and >0.6 tests on UNIT=4096.
    // pos/above tags are already proven; do not check them again through liquid().
    return water[index(pos)]>=(UNIT+4u)/5u
        &&water[index(above)]<(UNIT+4u)/5u
        &&valid(below)&&water[index(below)]>=UNIT*3u/5u+1u;
}
fn previous_wave(pos:vec2<i32>)->vec2<f32> {
    for(var offset=0;offset<=12;offset++) {
        let dy=select(-(offset+1)/2,offset/2,offset%2==0);
        let q=pos+vec2<i32>(0,dy);
        if !valid(q)||textureLoad(materials,q%1024,0).r!=0u{continue;}
        let i=index(q);let wave=vec2<f32>(bitcast<f32>(support[FIELD*3u+i]),bitcast<f32>(support[FIELD*4u+i]));
        if abs(wave.x)+abs(wave.y)>0.00001{return wave;}
    }
    return vec2<f32>(0);
}
fn neighbouring_surface(pos:vec2<i32>)->vec2<i32> {
    for(var offset=0;offset<=6;offset++) {
        let dy=select(-(offset+1)/2,offset/2,offset%2==0);
        let q=pos+vec2<i32>(0,dy);
        if free_surface(q){return q;}
    }
    return vec2<i32>(-1);
}
fn wave_neighbour(pos:vec2<i32>,side:i32)->vec2<i32> {
    let direction=vec2<i32>(side,0);
    let other=neighbouring_surface(pos+direction);
    if other.x<0{return other;}
    // All callers proved pos is free, and volume/masks stay immutable here.
    // A same-row candidate's reverse search therefore returns pos at offset 0.
    if (p.extra.z&128u)==0u&&other.y==pos.y{return other;}
    // Reciprocal links form an undirected graph, even around stepped banks
    // and several tiny pools stacked in the same column.
    if any(neighbouring_surface(other-direction)!=pos){return vec2<i32>(-1);}
    return other;
}
@compute @workgroup_size(8,8)
fn surface_waves(@builtin(global_invocation_id) id:vec3<u32>) {
    if idle_region(){return;}
    let pos=p.rect.xy+vec2<i32>(id.xy);if any(pos>=p.rect.zw)||!valid(pos){return;}
    let i=index(pos);
    if !free_surface(pos) {water[FIELD*3u+i]=0u;water[FIELD*4u+i]=0u;return;}
    let old=previous_wave(pos);
    let left_pos=wave_neighbour(pos,-1);let right_pos=wave_neighbour(pos,1);
    var left=old.x;var right=old.x;var far_left=old.x;var far_right=old.x;
    if left_pos.x>=0 {
        left=previous_wave(left_pos).x;far_left=left;
        let far=wave_neighbour(left_pos,-1);
        if far.x>=0{far_left=previous_wave(far).x;}
    }
    if right_pos.x>=0 {
        right=previous_wave(right_pos).x;far_right=right;
        let far=wave_neighbour(right_pos,1);
        if far.x>=0{far_right=previous_wave(far).x;}
    }
    let links=vec2<f32>(select(0.0,1.0,left_pos.x>=0),select(0.0,1.0,right_pos.x>=0));
    let acceleration=surface_acceleration(old.x,vec2<f32>(left,right),vec2<f32>(far_left,far_right),links,1764.0,120.0,3.0);
    var v=(old.y+acceleration/60.0)*0.965;
    var h=old.x+v/60.0;
    for(var n=0u;n<=p.extra.x;n++) {
        let impact=hydro[IMPACT_BASE+n];
        if impact.z<=0.0||abs(f32(pos.y)-impact.y)>6.0{continue;}
        let d=(f32(pos.x)+0.5-impact.x)/abs(impact.w);
        if abs(d)>6.0{continue;}
        // Depression and raised shoulders have zero net area in the continuum.
        let falling=impact.w>0.0;
        let profile=select(exp(-d*d*0.5)-0.5*exp(-d*d*0.125),surface_pulse(d),falling);
        h+=impact.z*profile*select(2.0,3.5,falling)*sign(impact.w)/f32(max(1u,p.extra.y));
        if falling {
            let shoulder=(abs(f32(pos.x)+0.5-impact.x)-abs(impact.w)*1.4)/2.4;
            v-=impact.z*6.0*surface_pulse(shoulder)/f32(max(1u,p.extra.y));
        }
    }
    for(var n=0u;n<p.mode.w;n++){let source=pours[n];if source.z!=0||source.w<=0||source.w>512||abs(f32(pos.y-source.y))>2.0{continue;}
        let d=f32(pos.x-source.x)/1.6;h+=0.055*(exp(-d*d*0.5)-0.5*exp(-d*d*0.125))/f32(max(1u,p.extra.y));}
    h=clamp(h,-10.0,10.0);v=clamp(v,-100.0,100.0);
    if abs(h)<0.0001&&abs(v)<0.0001 {h=0.0;v=0.0;}
    water[FIELD*3u+i]=bitcast<u32>(h);water[FIELD*4u+i]=bitcast<u32>(v);
}

// Diagnostic reference for numerical parity and measured speedups.
@compute @workgroup_size(64)
fn buoyancy_serial(@builtin(global_invocation_id) id:vec3<u32>) {
    let n=id.x;if n>=p.extra.x{return;}
    let b=rigids[n];
    // Fixed cliffs still displace water, but cannot receive buoyant forces.
    if (p.extra.z&1u)==0u&&(b.motion.w<=0.0||b.details.w>0.5){hydro[n]=vec4<f32>(0);return;}
    var area=0.0;var moment=0.0;
    let nx=u32(ceil(b.shape.x*0.5));let ny=u32(ceil(b.shape.y*0.5));
    for(var yy=0u;yy<ny;yy++){for(var xx=0u;xx<nx;xx++){
        let part=min(vec2<f32>(2),b.shape.xy-vec2<f32>(f32(xx*2u),f32(yy*2u)));
        let local=-b.shape.xy*0.5+vec2<f32>(f32(xx*2u),f32(yy*2u))+part*0.5;
        let world=b.pose.xy+vec2<f32>(local.x*b.pose.z-local.y*b.pose.w,local.x*b.pose.w+local.y*b.pose.z);
        if !rigid_inside(b,world){continue;}
        // Sample fluid outside the displaced silhouette. Reading the emptied
        // interior would make Archimedes' force disappear as soon as a box floats.
        let a=vec2<i32>(floor(vec2<f32>(b.pose.x-b.details.y-1.5,world.y)));
        let c=vec2<i32>(floor(vec2<f32>(b.pose.x+b.details.y+1.5,world.y)));
        let wet=max(hull_water(a,-1),hull_water(c,1));let volume=part.x*part.y*wet;
        area+=volume;moment+=volume*(world.x-b.pose.x);
    }}var flow=vec3<f32>(0);if area>0.0{for(var lane=0u;lane<64u;lane++){flow+=body_current(b,lane);}}
    hydro[n]=vec4<f32>(area,moment,flow.xy/max(flow.z,0.0001));
}

// Relax communicating free surfaces without making liquid compressible. Each
// invocation owns two entire columns, so surface writes cannot overlap. The
// frozen support field proves a flooded route; terrain and hulls are checked
// against their current masks. No readback or global flood fill is needed.
fn surface_at(q:vec2<i32>)->bool {
    if !valid(q)||solid(q)||water[index(q)]<UNIT/4u{return false;}
    let above=q-vec2<i32>(0,1);
    return valid(above)&&!solid(above)&&water[index(above)]<UNIT/4u;
}
fn column_surface_from(x:i32,first:i32)->vec2<i32> {
    for(var y=max(max(0,p.rect.y),first);y<p.rect.w;y++){
        let q=vec2<i32>(x,y);if surface_at(q){return q;}
    }
    return vec2<i32>(-1);
}
fn column_surface(x:i32)->vec2<i32> {
    if (p.extra.z&32u)!=0u {
        let row=bitcast<i32>(water[FIELD*7u+u32(x-p.rect.x)]);
        if row>=0{return vec2<i32>(x,row);}return vec2<i32>(-1);
    }
    return column_surface_from(x,p.rect.y);
}
@compute @workgroup_size(64)
fn cache_surfaces(@builtin(global_invocation_id) id:vec3<u32>) {
    if idle_region()||id.x>=u32(p.rect.z-p.rect.x){return;}
    let row=column_surface_from(p.rect.x+i32(id.x),p.rect.y).y;
    water[FIELD*7u+id.x]=bitcast<u32>(row);
}
// Cooperating lanes find the same first row; a known earlier row safely
// terminates later scans. The engine gate returns workgroup-uniform activity.
@compute @workgroup_size(64)
fn cache_surfaces_parallel(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let enabled=begin_first_match(lane,p.rect.w,u32(!idle_region()&&group.x<u32(p.rect.z-p.rect.x)));
    if enabled==0u{return;}
    let x=p.rect.x+i32(group.x);
    for(var y=max(0,p.rect.y)+i32(lane);y<p.rect.w;y+=64) {
        if y>=first_match_bound(){break;}
        if surface_at(vec2<i32>(x,y)){offer_first_match(y);break;}
    }
    let row=end_first_match(p.rect.w);
    if lane==0u {water[FIELD*7u+group.x]=bitcast<u32>(row);}
}

fn refresh_surface(q:vec2<i32>) {
    let at=FIELD*7u+u32(q.x-p.rect.x);let previous=bitcast<i32>(water[at]);
    let changed=vec2<i32>(max(max(0,p.rect.y),q.y),min(p.rect.w-1,q.y+1));
    if changed.x>changed.y||(previous>=0&&previous<changed.x){return;}
    var replacement=-1;
    for(var row=changed.x;row<=changed.y;row++) {
        if surface_at(vec2<i32>(q.x,row)){replacement=row;break;}
    }
    let plan=repair_first_match(previous,changed,replacement);
    var head=plan.x;
    if plan.y>=0 {head=column_surface_from(q.x,plan.y).y;}
    water[at]=bitcast<u32>(head);
}
@compute @workgroup_size(64)
fn connected_surface(@builtin(global_invocation_id) id:vec3<u32>) {
    if idle_region(){return;}
    let stride=i32(p.mode.y);let lane=i32(id.x);
    let x=p.rect.x+lane+(lane& ~(stride-1))+stride*i32(p.mode.z);
    if x<p.rect.x||x+stride>=p.rect.z{return;}
    let a=column_surface(x);let b=column_surface(x+stride);
    if a.x<0||b.x<0{return;}
    let ia=index(a);let ib=index(b);
    let va=water[ia];let vb=water[ib];
    let ha=f32(a.y)+1.0-min(1.0,f32(va)/f32(UNIT));
    let hb=f32(b.y)+1.0-min(1.0,f32(vb)/f32(UNIT));
    if abs(ha-hb)<0.02{return;}
    var connected=false;
    let start=max(a.y,b.y);
    for(var y=min(a.y,b.y);y<=min(start+64,p.rect.w-1);y++){
        let qa=vec2<i32>(a.x,y);let qb=vec2<i32>(b.x,y);
        if y>=a.y&&(!valid(qa)||solid(qa)||water[index(qa)]<UNIT/4u){break;}
        if y>=b.y&&(!valid(qb)||solid(qb)||water[index(qb)]<UNIT/4u){break;}
        if y<start+2{continue;}
        var open=true;
        for(var dx=1;dx<stride;dx++){
            let q=vec2<i32>(x+dx,y);
            if !valid(q)||solid(q)||support[index(q)]<UNIT/2u{open=false;break;}
        }
        if open{connected=true;break;}
    }
    if !connected{return;}
    var src=a;var dst=b;
    if hb<ha{src=b;dst=a;}
    let si=index(src);let sv=water[si];
    if water[index(dst)]>=UNIT{dst-=vec2<i32>(0,1);}
    if !valid(dst)||solid(dst){return;}
    let di=index(dst);let dv=water[di];
    let amount=min(min(sv,UNIT-min(UNIT,dv)),u32(min(0.5,abs(ha-hb)*0.5)*f32(UNIT)));
    transport_momentum(si,di,sv,dv,i32(amount));
    water[si]=sv-amount;water[di]=dv+amount;
    // Paired columns are disjoint in this pass. Only these edits and the rows
    // immediately below them can change the first eligible surface.
    if amount>0u&&(p.extra.z&32u)!=0u {refresh_surface(src);refresh_surface(dst);}

}
