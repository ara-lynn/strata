// Stable chips, independent of material IDs, colours or terrain access.
fn grain_hash(p:vec2<i32>,seed:u32)->u32 {
 var h=u32(p.x)*374761393u^u32(p.y)*668265263u^seed;
 h=(h^(h>>13u))*1274126177u;return h^(h>>16u);
}
fn grain_noise(p:vec2<f32>,seed:u32)->f32 {
 let a=vec2<i32>(floor(p));let f=fract(p);let t=f*f*(3.0-2.0*f);
 let n=vec4<f32>(f32(grain_hash(a,seed)&255u),f32(grain_hash(a+vec2<i32>(1,0),seed)&255u),f32(grain_hash(a+vec2<i32>(0,1),seed)&255u),f32(grain_hash(a+vec2<i32>(1,1),seed)&255u))/127.5-1.0;
 return mix(mix(n.x,n.y,t.x),mix(n.z,n.w,t.x),t.y);
}
fn grain_contains(q:vec2<i32>,size:vec2<i32>,seed:u32)->bool {
 if any(q<vec2<i32>(0))||any(q>=size){return false;}
 let p=(vec2<f32>(q)+vec2<f32>(0.5))/vec2<f32>(size)*2.0-1.0;
 let v=vec2<f32>(p.x*select(-1.0,1.0,(seed&1u)!=0u)+(f32((seed>>3u)&3u)-1.5)*0.13*p.y,p.y);
 let a=abs(v);let d=dot(v,v);
 switch (seed>>6u)%6u {
 case 0u:{return d<=1.0;}
 case 1u:{return max(a.x,a.y)<0.98&&a.x+a.y<1.48&&v.x*0.6+v.y<1.05;}
 case 2u:{return a.x*0.8+a.y<1.12&&d<1.22;}
 case 3u:{return v.x> -0.94&&v.x<0.78-0.28*v.y&&a.x+a.y<1.5;}
 case 4u:{return abs(v.x+0.3*v.y)+0.75*a.y<1.1&&d<1.25;}
 default:{return d<1.08&&v.x-v.y*0.5<0.79;}
 }
}
fn grain_size(h:u32)->i32 {
 if h%10u<7u{return 2+i32((h>>4u)&1u);}
 if h%10u<9u{return 3+i32((h>>4u)&1u);}
 return 5+i32((h>>4u)%3u);
}
struct GrainChip {origin:vec2<i32>,size:vec2<i32>,seed:u32,shape:vec2<f32>,height:f32,variation:f32,valid:bool};
fn grain_sample(p:vec2<i32>,kind:u32,frequency:f32,coverage:f32,max_size:i32,cluster:f32,seed:u32)->GrainChip {
 var c:GrainChip;c.valid=false;
 let spacing=max(select(2,5,kind==3u),i32(floor(select(2.0,1.0,kind==3u)/max(frequency,0.02)+0.5)));
 let row=i32(floor(f32(p.y)/f32(spacing)));let offset=i32(grain_hash(vec2<i32>(row,97),seed)%u32(spacing));
 let shifted=p+vec2<i32>(offset,0);let tile=vec2<i32>(floor(vec2<f32>(shifted)/f32(spacing)));
 let h=grain_hash(tile,seed);let sh=grain_hash(tile+vec2<i32>(19,173),seed);
 let size=min(select(vec2<i32>(grain_size(sh),grain_size(sh>>11u)),vec2<i32>(1+i32((h>>7u)&1u)),kind==1u),vec2<i32>(min(spacing,max_size)));
 let jitter=vec2<i32>(i32((h>>8u)%5u)-2,i32((h>>12u)%5u)-2);
 let origin=tile*spacing+clamp(vec2<i32>(spacing/2)+jitter-size/2,vec2<i32>(0),vec2<i32>(spacing)-size)-vec2<i32>(offset,0);
 let q=p-origin;if !grain_contains(q,size,sh){return c;}
 let group=grain_noise(vec2<f32>(tile)*0.29+vec2<f32>(17,43),seed);
 var abundance=select(1.0,clamp(0.75+group*1.65,0.08,1.65),kind==3u);
 if cluster>0.0 {abundance*=smoothstep(cluster,cluster+0.2,group);}
 if f32(h&255u)/255.0>=min(0.95,coverage*abundance){return c;}
 c.origin=origin;c.size=size;c.seed=sh;c.shape=(vec2<f32>(q)+vec2<f32>(0.5))/vec2<f32>(size)*2.0-1.0;
 c.height=0.86+0.14*max(0.0,1.0-dot(c.shape,c.shape));c.variation=f32((h>>24u)&3u)/3.0;c.valid=true;return c;
}
