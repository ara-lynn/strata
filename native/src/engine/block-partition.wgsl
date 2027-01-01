struct BlockCell {key:vec2<i32>,bounds:vec4<i32>,edge:f32,hash:u32};
fn block_hash(p:vec2<i32>,seed:u32)->u32 {
 var h=u32(p.x)*374761393u^u32(p.y)*668265263u^seed*2246822519u;
 h=(h^(h>>13u))*1274126177u;return h^(h>>16u);
}
fn block_div(x:i32,n:i32)->i32 {return x/n-select(0,1,x%n<0);}
fn block_sample(pixel:vec2<i32>,seed:u32,scale:i32)->BlockCell {
 let jitter=block_hash(pixel,seed^317u);
 let raw=pixel*256+vec2<i32>(128)+vec2<i32>(i32(jitter&127u)-64,i32((jitter>>8u)&127u)-64);
 let point=vec2<i32>(block_div(raw.x,scale),block_div(raw.y,scale));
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

 var border=1e10;
 for(var y=-2;y<=2;y++){for(var x=-2;x<=2;x++) {
  let cell=tile+vec2<i32>(x,y);let h=block_hash(cell,seed);
  let a=vec2<i32>(2+i32(h%15u),2+i32((h>>8u)%11u));
  let g=block_hash(cell,seed^193u);let b=vec2<i32>(2+i32(g%15u),2+i32((g>>8u)%11u));let delta=a-b;
  for(var n=0;n<2;n++) {
   let candidate=vec2<i32>(cell.x*2+n,cell.y);
   if all(candidate==key)||n==1&&(((h>>20u)&3u)!=0u||dot(vec2<f32>(delta),vec2<f32>(delta))<25.0){continue;}
   let pos=(cell*vec2<i32>(18,14)+select(a,b,n==1))*256;let d=point-pos;let difference=pos-site;
   let squared=d.x*d.x+d.y*d.y;
   border=min(border,f32(squared-first)/(512.0*length(vec2<f32>(difference)))*f32(scale));
  }
 }}
 let center=site/256;
 return BlockCell(key,vec4<i32>(center-vec2<i32>(21),center+vec2<i32>(22))*scale,border,block_hash(key,seed));
}
