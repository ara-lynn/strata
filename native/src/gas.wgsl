struct Params {origins:vec4<i32>, time:vec4<f32>, wind:vec4<f32>,flow:vec4<i32>,radial:vec4<f32>,air:AirWind};
struct Source {position:vec4<f32>,flow:vec4<f32>};
@group(0) @binding(0) var<storage,read> previous:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> next:array<vec4<f32>>;
@group(0) @binding(2) var materials:texture_2d<u32>;
@group(0) @binding(3) var<storage,read> water:array<u32>;
@group(0) @binding(4) var<storage,read> tags:array<vec4<i32>>;
@group(0) @binding(5) var<storage,read> bodies:array<u32>;
@group(0) @binding(6) var<storage,read> sources:array<Source>;
@group(0) @binding(7) var<storage,read> probes:array<vec4<i32>>;
@group(0) @binding(8) var<storage,read_write> feedback:array<vec4<f32>>;
@group(0) @binding(9) var<uniform> p:Params;
@group(0) @binding(10) var local_flow:texture_2d<f32>;
@group(0) @binding(11) var local_field:texture_2d<f32>;
fn loaded(world:vec2<i32>)->bool {
    if any(world<vec2<i32>(0))||world.x>=16384||world.y>=5120{return false;}
    let c=world/128;let tag=tags[(c.y%8)*8+c.x%8];return tag.z==1&&all(tag.xy==c);
}
fn wi(world:vec2<i32>)->u32{let c=world/128;let a=world%128;return u32(((c.y%8)*8+c.x%8)*16384+a.y*128+a.x);}
fn wet(world:vec2<i32>)->f32{if !loaded(world){return 0.0;}return f32(water[wi(world)])/4096.0;}
fn blocked(world:vec2<i32>)->bool{if !loaded(world){return true;}return textureLoad(materials,world%1024,0).r!=0u||bodies[wi(world)]!=0u;}
fn fetch(at:vec2<i32>)->vec4<f32>{if any(at<vec2<i32>(0))||any(at>=vec2<i32>(512)){return vec4<f32>(0);}var v=previous[u32(at.y*512+at.x)];if p.wind.y>=2.0 {v.z=unpack2x16float(bitcast<u32>(v.z)&65535u).x;}return v;}
fn sample(at:vec2<f32>)->vec4<f32>{let a=vec2<i32>(floor(at));let f=fract(at);return mix(mix(fetch(a),fetch(a+vec2<i32>(1,0)),f.x),mix(fetch(a+vec2<i32>(0,1)),fetch(a+vec2<i32>(1,1)),f.x),f.y);}
@compute @workgroup_size(8,8)
fn advect(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id.xy>=vec2<u32>(512)){return;}
    let local=vec2<i32>(id.xy);let world=local+p.origins.zw;let index=id.y*512u+id.x;let dt=p.time.x;
    if blocked(world){next[index]=vec4<f32>(0);return;}
    let old=vec2<f32>(world-p.origins.xy);let current=sample(old);
    let t=p.time.y/60.0;let wx=f32(world.x);let wy=f32(world.y);
    let curl=vec2<f32>(sin(wy*0.1+t*1.9)+sin(wx*0.053-wy*0.067+t),cos(wx*0.1-t*1.3));
    var velocity=current.zw+vec2<f32>(p.wind.x,-12.0-max(0.0,current.y)*24.0)+curl*7.0;
    velocity=clamp(velocity,vec2<f32>(-240),vec2<f32>(240));
    var field_delta=vec2<f32>(0);
    if dt>0.0 && p.radial.z>0.0 && all(world>=p.flow.xy)&&all(world<p.flow.xy+vec2<i32>(512)) {
        let basis=textureLoad(local_field,world&vec2<i32>(511),0);
        let magnetic=mix(p.radial.x,p.radial.y,smoothstep(0.05,0.5,current.y));
        let changed=clamp(velocity+field_acceleration(basis,magnetic)*dt,vec2<f32>(-240),vec2<f32>(240));
        field_delta=changed-velocity;velocity=changed;
    }
    var flow_delta=vec2<f32>(0);
    if dt>0.0 && (p.wind.z>0.0||p.wind.w>0.0) && all(world>=p.flow.xy)&&all(world<p.flow.xy+vec2<i32>(512)) {
        let field=textureLoad(local_flow,world&vec2<i32>(511),0);
        let rate=mix(p.wind.z,p.wind.w,smoothstep(0.05,0.5,current.y));
        flow_delta=flow_delta_velocity(velocity,field.xyz,rate*dt,240.0);velocity+=flow_delta;
    }
    if dt>0.0 && p.air.info.x>0.0 {
        var sum=vec3<f32>(0);
        for(var n=0u;n<u32(p.air.info.x);n++){sum+=air_weighted_kernel(p.air.kernels[n],vec2<f32>(world)+vec2<f32>(0.5));}
        let air=air_normalize(sum);
        let rate=mix(p.air.info.y,p.air.info.z,smoothstep(0.05,0.5,current.y));
        let delta=flow_delta_velocity(velocity,air,rate*dt,240.0);
        flow_delta+=delta;velocity+=delta;
    }
    var origin=old-velocity*dt;
    for(var n=1;n<=4;n++){let point=vec2<i32>(vec2<f32>(world)-velocity*dt*f32(n)/4.0);if blocked(point){origin=old;break;}}
    var kind=0u;
    let marker=vec2<i32>(round(origin));
    if p.wind.y>=2.0&&all(marker>=vec2<i32>(0))&&all(marker<vec2<i32>(512)) {kind=(bitcast<u32>(previous[u32(marker.y*512+marker.x)].z)>>16u)&255u;}
    var gas=sample(origin);gas.x*=exp(-dt*0.85);if gas.y>0.0{gas.y=max(0.0,gas.y-dt*1.8);}else{gas.y=min(0.0,gas.y+dt*0.3);}
    gas.z*=exp(-dt*2.8);gas.w*=exp(-dt*2.8);
    gas.z+=flow_delta.x+field_delta.x;gas.w+=flow_delta.y+field_delta.y;
    let bin=sources[256u+(id.y/16u)*32u+id.x/16u].position.xy;
    for(var n=0u;n<u32(bin.y);n++){
        let ri=u32(bin.x)+n;let packed=sources[1280u+ri/8u];let component=ri%8u;var si=0u;
        if component<4u{si=u32(packed.position[component]);}else{si=u32(packed.flow[component-4u]);}
        let source=sources[si];let d=vec2<f32>(world)+vec2<f32>(0.5)-source.position.xy;
        if dot(d,d)<source.position.z*source.position.z {
            // Continuous lobes, contained inside the source radius (and its tile bins).
            // The envelope feathers the contact patch instead of stamping a uniform core.
            let lobes=sin(wx*0.77+wy*0.43+t*7.0)+0.5*sin(wy*1.13-wx*0.39-t*5.0);
            let radius=source.position.z*(0.85+0.1*lobes);
            let weight=1.0-smoothstep(0.0,radius,length(d));
            if p.wind.y>0.0&&weight>0.15&&source.position.w*weight>=gas.y {kind=u32(source.flow.z);}
            gas.x=max(gas.x,weight*0.95);if source.position.w<0.0 {gas.y=min(gas.y,source.position.w*weight);}else{gas.y=max(gas.y,source.position.w*weight);}gas=vec4<f32>(gas.xy,mix(gas.zw,source.flow.xy,weight*0.8));
        }
    }
    if wet(world)>0.12 {if gas.y>0.0{if gas.y>0.05{gas.x=max(gas.x,0.3);}gas.y=-min(0.25,gas.y);}gas.z*=0.3;gas.w*=0.3;}
    if gas.x<0.006{gas.x=0.0;gas.y=0.0;if p.time.z==0.0||dot(gas.zw,gas.zw)<0.0001{gas=vec4<f32>(0);}}if p.wind.y>0.0 {if gas.y<=0.01||gas.x<0.006 {kind=0u;}gas.z=bitcast<f32>((pack2x16float(vec2<f32>(gas.z,0))&65535u)|((kind&255u)<<16u));}
    next[index]=gas;
}
// Swept cosmetic contact against the actual filled portion of each liquid cell.
fn spark_cell(cell:vec2<i32>,path_start:vec2<f32>,path_end:vec2<f32>)->bool {
    if !loaded(cell)||blocked(cell){return false;}
    let fill=wet(cell);if fill<=0.04{return false;}
    let lo=vec2<f32>(f32(cell.x),f32(cell.y)+1.0-min(1.0,fill));let hi=vec2<f32>(cell)+vec2<f32>(1);
    let delta=path_end-path_start;var enter=0.0;var leave=1.0;
    for(var axis=0u;axis<2u;axis++){
        if abs(delta[axis])<0.0000001 {if path_start[axis]<lo[axis]||path_start[axis]>hi[axis]{return false;}}
        else{let a=(lo[axis]-path_start[axis])/delta[axis];let b=(hi[axis]-path_start[axis])/delta[axis];enter=max(enter,min(a,b));leave=min(leave,max(a,b));}
    }
    return enter<=leave;
}
fn spark_path(path_start:vec2<f32>,path_end:vec2<f32>)->bool {
    let d=path_end-path_start;var cell=vec2<i32>(floor(path_start));let end=vec2<i32>(floor(path_end));
    if spark_cell(cell,path_start,path_end){return true;}
    let step=vec2<i32>(sign(d));var stride=vec2<f32>(1e20);var next=vec2<f32>(1e20);
    for(var axis=0u;axis<2u;axis++){if d[axis]!=0.0 {stride[axis]=1.0/abs(d[axis]);next[axis]=(f32(cell[axis])+select(0.0,1.0,step[axis]>0)-path_start[axis])/d[axis];}}
    for(var n=0;n<1030;n++){
        if all(cell==end)||min(next.x,next.y)>1.0{break;}
        if abs(next.x-next.y)<=0.00001 {
            if spark_cell(cell+vec2<i32>(step.x,0),path_start,path_end)||spark_cell(cell+vec2<i32>(0,step.y),path_start,path_end){return true;}
            cell+=step;next+=stride;
        }else if next.x<next.y {cell.x+=step.x;next.x+=stride.x;}else{cell.y+=step.y;next.y+=stride.y;}
        if spark_cell(cell,path_start,path_end){return true;}
    }
    return false;
}
// A cell-conservative forecast for drops whose direction may change. The first
// wet cell is a contact; uninspected cells beyond a contact/blocker are not reusable.
fn rain_sweep_cell(q:vec2<i32>,base:vec2<i32>)->vec4<f32> {
    let relative=q-base;let packed=(u32(relative.x)&63u)|((u32(relative.y)&63u)<<6u);
    if !loaded(q)||blocked(q){return vec4<f32>(-1,0,0,f32(packed));}
    let volume=wet(q);if volume<=0.05{return vec4<f32>(0);}
    var point=vec2<f32>(q)+vec2<f32>(0.5,1.0-min(1.0,volume));
    for(var up=0;up<=32;up++){
        let t=q-vec2<i32>(0,up);if !loaded(t)||blocked(t){break;}let v=wet(t);
        if v>0.05&&wet(t-vec2<i32>(0,1))<0.05 {
            var wave=bitcast<f32>(water[3145728u+wi(t)]);
            for(var depth=1;depth<=12;depth++){if blocked(t+vec2<i32>(0,depth)){let bed=f32(depth-1);wave=clamp(wave,-bed,bed)*smoothstep(0.0,11.0,bed);break;}}
            point.y=f32(t.y)+1.0-min(1.0,v)+wave;break;
        }
    }
    return vec4<f32>(1,point,f32(packed));
}
fn rain_sweep(path_start:vec2<f32>,path_end:vec2<f32>)->vec4<f32> {
    let d=path_end-path_start;var cell=vec2<i32>(floor(path_start));let end=vec2<i32>(floor(path_end));
    let base=cell;var result=rain_sweep_cell(cell,base);if result.x!=0.0{return result;}
    let step=vec2<i32>(sign(d));var stride=vec2<f32>(1e20);var next=vec2<f32>(1e20);
    for(var axis=0u;axis<2u;axis++){if d[axis]!=0.0 {stride[axis]=1.0/abs(d[axis]);next[axis]=(f32(cell[axis])+select(0.0,1.0,step[axis]>0)-path_start[axis])/d[axis];}}
    for(var n=0;n<96;n++){
        if all(cell==end)||min(next.x,next.y)>1.0{break;}
        if abs(next.x-next.y)<=0.00001 {
            result=rain_sweep_cell(cell+vec2<i32>(step.x,0),base);if result.x!=0.0{return result;}
            result=rain_sweep_cell(cell+vec2<i32>(0,step.y),base);if result.x!=0.0{return result;}
            cell+=step;next+=stride;
        }else if next.x<next.y {cell.x+=step.x;next.x+=stride.x;}else{cell.y+=step.y;next.y+=stride.y;}
        result=rain_sweep_cell(cell,base);if result.x!=0.0{return result;}
    }
    return vec4<f32>(0,0,0,4096.0);
}

@compute @workgroup_size(64)
fn query(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=u32(p.time.w){return;}let world=probes[id.x].xy;let local=world-p.origins.zw;
    if probes[id.x].w==10 {
        var words=vec4<u32>(0);var valid=0u;
        for(var n=0u;n<16u;n++) {
            let at=world+vec2<i32>(i32(n%4u),i32(n/4u));
            if !loaded(at){continue;}
            valid|=1u<<n;let v=wet(at);
            let level=select(24u+u32(ceil(clamp(v-1.0,0.0,7.0))),u32(ceil(clamp(v,0.0,1.0)*24.0)),v<=1.0);
            let bit=n*5u;let word=bit/24u;let shift=bit%24u;
            words[word]|=(level<<shift)&16777215u;
            if shift>19u{words[word+1u]|=level>>(24u-shift);}
        }
        words.w|=valid<<8u;feedback[id.x]=vec4<f32>(words);return;
    }
    if (probes[id.x].w&255)==9 {
        let packed=bitcast<u32>(probes[id.x].w);var dx=i32((packed>>8u)&4095u);var dy=i32((packed>>20u)&4095u);
        if dx>=2048{dx-=4096;}if dy>=2048{dy-=4096;}
        let a=vec2<f32>(probes[id.x].xy)/128.0;
        feedback[id.x]=rain_sweep(a,a+vec2<f32>(f32(dx),f32(dy))/128.0);return;
    }
    if probes[id.x].w==8 {
        let amount=wet(world);var flow=vec2<f32>(0);
        if amount>0.0&&!blocked(world){let at=wi(world);flow=clamp(vec2<f32>(bitcast<f32>(water[1048576u+at]),bitcast<f32>(water[2097152u+at])),vec2<f32>(-240),vec2<f32>(240));}
        feedback[id.x]=vec4<f32>(min(1.0,amount),0,flow);return;
    }
    if (probes[id.x].w&255)==7 {
        let packed=bitcast<u32>(probes[id.x].w);var dx=i32((packed>>8u)&4095u);var dy=i32((packed>>20u)&4095u);
        if dx>=2048{dx-=4096;}if dy>=2048{dy-=4096;}
        let path_start=vec2<f32>(probes[id.x].xy)*0.25;let path_end=path_start+vec2<f32>(f32(dx),f32(dy))*0.25;
        feedback[id.x]=vec4<f32>(select(0.0,1.0,spark_path(path_start,path_end)),0,0,0);return;
    }
    if (probes[id.x].w&255)==4 {
        var dx=(probes[id.x].w>>8)&255;if dx>=128{dx-=256;}let dy=(probes[id.x].w>>16)&255;
        let steps=max(abs(dx),dy);var hit=false;var point=vec2<f32>(world);
        for(var n=0;n<=steps;n++){let q=world+vec2<i32>(round(vec2<f32>(f32(dx),f32(dy))*f32(n)/f32(max(1,steps))));
            if !loaded(q)||blocked(q){break;}let volume=wet(q);
            if volume>0.05 {point=vec2<f32>(q)+vec2<f32>(0.5,1.0-min(1.0,volume));
                for(var up=0;up<=32;up++){let t=q-vec2<i32>(0,up);if !loaded(t)||blocked(t){break;}let v=wet(t);if v>0.05&&wet(t-vec2<i32>(0,1))<0.05 {var wave=bitcast<f32>(water[3145728u+wi(t)]);for(var depth=1;depth<=12;depth++){if blocked(t+vec2<i32>(0,depth)){let bed=f32(depth-1);wave=clamp(wave,-bed,bed)*smoothstep(0.0,11.0,bed);break;}}point.y=f32(t.y)+1.0-min(1.0,v)+wave;break;}}
                hit=true;break;}}
        feedback[id.x]=vec4<f32>(select(0.0,1.0,hit),point,0);return;
    }
    if probes[id.x].w==3 {
        var surface=-1.0;
        // Ignore a displaced body's dry interior as a free surface. Query its
        // neighbouring columns as well, so bubbles beneath a hull can rise around it.
        for(var side=-1;side<=1;side++) {
            let column=world+vec2<i32>(side*32,0);var connected=true;
            for(var dx=1;dx<=abs(side*32);dx++){let q=world+vec2<i32>(sign(side)*dx,0);if !loaded(q)||textureLoad(materials,q%1024,0).r!=0u{connected=false;break;}}
            if !connected{continue;}
            for(var d=0;d<=64;d++){let q=column-vec2<i32>(0,d);if !loaded(q)||textureLoad(materials,q%1024,0).r!=0u{break;}
                if blocked(q)||blocked(q-vec2<i32>(0,1)){continue;}
                let volume=wet(q);if volume>0.05&&wet(q-vec2<i32>(0,1))<0.05 {var wave=bitcast<f32>(water[3145728u+wi(q)]);
                    for(var depth=1;depth<=12;depth++){if blocked(q+vec2<i32>(0,depth)){let bed=f32(depth-1);wave=clamp(wave,-bed,bed)*smoothstep(0.0,11.0,bed);break;}}
                    let h=f32(q.y)+1.0-min(1.0,volume)+wave;if surface<0.0||h<surface{surface=h;}break;}}
        }
        var flow=vec2<f32>(0);if loaded(world){let at=wi(world);flow=vec2<f32>(bitcast<f32>(water[1048576u+at]),bitcast<f32>(water[2097152u+at]));}
        feedback[id.x]=vec4<f32>(wet(world),surface,flow);return;
    }
    if probes[id.x].w==2 {
        var amount=0.0;var point=world;
        let offsets=array<vec2<i32>,5>(vec2<i32>(0),vec2<i32>(0,-1),vec2<i32>(-1,0),vec2<i32>(1,0),vec2<i32>(0,1));
        for(var i=0u;i<5u;i++){let q=world+offsets[i];let v=wet(q);if v>amount{amount=v;point=q;}}
        feedback[id.x]=vec4<f32>(amount,vec2<f32>(point),0);return;
    }
    if probes[id.x].w==1 {
        var surface=-1.0;var distance=1e6;
        for(var y=-12;y<=12;y++) {let q=world+vec2<i32>(0,y);let volume=wet(q);
            if volume>0.02&&wet(q-vec2<i32>(0,1))<0.02&&!blocked(q) {
                var wave=bitcast<f32>(water[3145728u+wi(q)]);
                for(var depth=1;depth<=12;depth++){if blocked(q+vec2<i32>(0,depth)){let bed=f32(depth-1);wave=clamp(wave,-bed,bed)*smoothstep(0.0,11.0,bed);break;}}
                let h=f32(q.y)+1.0-clamp(volume,0.0,1.0)+wave;let d=abs(h-f32(world.y));if d<distance {distance=d;surface=h;}
            }
        }
        var velocity=vec2<f32>(0);if loaded(world){let i=wi(world);velocity=vec2<f32>(bitcast<f32>(water[1048576u+i]),bitcast<f32>(water[2097152u+i]));}
        feedback[id.x]=vec4<f32>(wet(world),surface,velocity);return;
    }
    var heat=0.0;var smoke=0.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){let v=fetch(local+vec2<i32>(x,y));heat=max(heat,v.y);smoke=max(smoke,v.x);}}
    if probes[id.x].w==6 {
        let amount=wet(world);var flow=vec2<f32>(0);
        if amount>0.0&&!blocked(world){let at=wi(world);flow=clamp(vec2<f32>(bitcast<f32>(water[1048576u+at]),bitcast<f32>(water[2097152u+at])),vec2<f32>(-240),vec2<f32>(240));}
        feedback[id.x]=vec4<f32>(heat,amount,flow);return;
    }
    feedback[id.x]=vec4<f32>(heat,wet(world),smoke,0);
}
