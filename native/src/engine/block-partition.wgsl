struct BlockCell {key:vec2<i32>,bounds:vec4<i32>,edge:f32,hash:u32,corner:f32,local:vec2<f32>};
fn block_hash(p:vec2<i32>,seed:u32)->u32 {
 var h=u32(p.x)*374761393u^u32(p.y)*668265263u^seed*2246822519u;
 h=(h^(h>>13u))*1274126177u;return h^(h>>16u);
}
fn block_div(x:i32,n:i32)->i32 {return x/n-select(0,1,x%n<0);}
fn block_bounds(pixel:vec2<i32>,center:vec2<i32>,m:vec4<i32>)->vec4<i32> {
 if m.y==0&&m.z==0&&m.x==m.w&&(m.x==256||m.x==128) {return vec4<i32>(center-vec2<i32>(21),center+vec2<i32>(22))*(256/m.x);}
 let det=m.x*m.w-m.y*m.z;
 let origin=vec2<i32>(pixel.x*m.x+pixel.y*m.y,pixel.x*m.z+pixel.y*m.w);
 var lo=vec2<i32>(2147483647);var hi=vec2<i32>(-2147483647);
 for(var y=0;y<2;y++){for(var x=0;x<2;x++) {
  let q=(center+vec2<i32>(select(-21,22,x==1),select(-21,22,y==1)))*256-origin;
  let n=vec2<i32>(m.w*q.x-m.y*q.y,-m.z*q.x+m.x*q.y);
  lo=min(lo,pixel+vec2<i32>(block_div(n.x,det),block_div(n.y,det))-vec2<i32>(1));
  hi=max(hi,pixel-vec2<i32>(block_div(-n.x,det),block_div(-n.y,det))+vec2<i32>(1));
 }}
 return vec4<i32>(lo,hi);
}
fn block_query(pixel:vec2<i32>,seed:u32,m:vec4<i32>,with_bounds:bool)->BlockCell {
 let jitter=block_hash(pixel,seed^317u);
 let j=vec2<i32>(128)+vec2<i32>(i32(jitter&127u)-64,i32((jitter>>8u)&127u)-64);
 let point=vec2<i32>(pixel.x*m.x+pixel.y*m.y+block_div(j.x*m.x+j.y*m.y,256),pixel.x*m.z+pixel.y*m.w+block_div(j.x*m.z+j.y*m.w,256));
 let unit=256.0/sqrt(f32(m.x*m.w-m.y*m.z));
 let tile=vec2<i32>(block_div(point.x,18*256),block_div(point.y,14*256));
 var first=2147483647;var key=vec2<i32>(2147483647);var site=vec2<i32>(0);
 for(var y=-2;y<=2;y++){for(var x=-2;x<=2;x++) {
  let cell=tile+vec2<i32>(x,y);let h=block_hash(cell,seed);
  let a=vec2<i32>(2+i32(h%15u),2+i32((h>>8u)%11u));
  let g=block_hash(cell,seed^193u);let b=vec2<i32>(2+i32(g%15u),2+i32((g>>8u)%11u));
  let delta=a-b;
  for(var n=0;n<2;n++) {
   if n==1&&(((h>>20u)&3u)!=0u||dot(vec2<f32>(delta),vec2<f32>(delta))<25.0){continue;}
   let candidate=vec2<i32>(cell.x*2+n,cell.y);let pos=(cell*vec2<i32>(18,14)+select(a,b,n==1))*256;
   let d=point-pos;let distance=d.x*d.x+d.y*d.y;
   let before=candidate.x<key.x||(candidate.x==key.x&&candidate.y<key.y);
   if distance<first||(distance==first&&before) {first=distance;key=candidate;site=pos;}

  }
 }}

 var border=1e10;var corner=1e10;
 for(var y=-2;y<=2;y++){for(var x=-2;x<=2;x++) {
  let cell=tile+vec2<i32>(x,y);let h=block_hash(cell,seed);
  let a=vec2<i32>(2+i32(h%15u),2+i32((h>>8u)%11u));
  let g=block_hash(cell,seed^193u);let b=vec2<i32>(2+i32(g%15u),2+i32((g>>8u)%11u));let delta=a-b;
  for(var n=0;n<2;n++) {
   let candidate=vec2<i32>(cell.x*2+n,cell.y);
   if all(candidate==key)||n==1&&(((h>>20u)&3u)!=0u||dot(vec2<f32>(delta),vec2<f32>(delta))<25.0){continue;}
   let pos=(cell*vec2<i32>(18,14)+select(a,b,n==1))*256;let d=point-pos;let difference=pos-site;
   let squared=d.x*d.x+d.y*d.y;
   let distance=f32(squared-first)/(512.0*length(vec2<f32>(difference)))*unit;
   if distance<border {corner=border;border=distance;}else{corner=min(corner,distance);}
  }
 }}
 let center=site/256;
 var bounds=vec4<i32>(0);if with_bounds {bounds=block_bounds(pixel,center,m);}
 return BlockCell(key,bounds,border,block_hash(key,seed),corner,vec2<f32>(point-site)/256.0);
}

fn block_sample(pixel:vec2<i32>,seed:u32,scale:i32)->BlockCell {return block_transformed(pixel,seed,vec4<i32>(256/scale,0,0,256/scale));}
fn block_rounded_edge(edge:f32,corner:f32,radius:f32)->f32 {
 if radius<=0.0{return edge;}let h=max(radius-abs(corner-edge),0.0);return max(0.0,edge-h*h/(4.0*radius));
}

fn block_transformed(pixel:vec2<i32>,seed:u32,m:vec4<i32>)->BlockCell {return block_query(pixel,seed,m,true);}
