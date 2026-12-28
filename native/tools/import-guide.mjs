// Import the user-supplied sprite sheet without dependencies or palette changes.
// Source contains two appearances plus detached body-part sprites. Use the
// upper Guide appearance (authored facing left): idle, jump, 14 walking poses and 10 action poses.
import {readFileSync,writeFileSync} from 'node:fs';
import {inflateSync} from 'node:zlib';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const gameURL=process.argv[2]?pathToFileURL(resolve(process.argv[2])+'/'):new URL('../../games/strata/',import.meta.url);
const pngURL=new URL('assets/guide.png',gameURL);
const outputURL=new URL('assets/guide.rgba',gameURL);
const png=readFileSync(pngURL);let chunks=[],width,height;
for(let i=8;i<png.length;){const n=png.readUInt32BE(i),tag=png.toString('ascii',i+4,i+8);
 if(tag==='IHDR'){width=png.readUInt32BE(i+8);height=png.readUInt32BE(i+12);if(png[i+16]!==8||png[i+17]!==6||png[i+20]!==0)throw Error('Expected 8-bit non-interlaced RGBA PNG');}
 if(tag==='IDAT')chunks.push(png.subarray(i+8,i+8+n));i+=n+12;}
if(width!==529||height!==199)throw Error('Unexpected Guide sheet dimensions');
const stride=width*4,raw=inflateSync(Buffer.concat(chunks)),pixels=Buffer.alloc(width*height*4);
for(let y=0;y<height;y++){const filter=raw[y*(stride+1)];for(let x=0;x<stride;x++){
 let z=raw[y*(stride+1)+1+x],a=x>=4?pixels[y*stride+x-4]:0,b=y?pixels[(y-1)*stride+x]:0,c=y&&x>=4?pixels[(y-1)*stride+x-4]:0;
 if(filter===1)z+=a;else if(filter===2)z+=b;else if(filter===3)z+=Math.floor((a+b)/2);else if(filter===4){let p=a+b-c,pa=Math.abs(p-a),pb=Math.abs(p-b),pc=Math.abs(p-c);z+=pa<=pb&&pa<=pc?a:pb<=pc?b:c;}else if(filter!==0)throw Error('Invalid PNG filter');
 pixels[y*stride+x]=z&255;
}}
const backdrop=new Set([0x79e6ea,0x277477,0x37b1b6,0x143a3c]);
const at=(x,y)=>{if(x<0||y<0||x>=width||y>=height)return 0;const i=(y*width+x)*4;const rgb=pixels.readUIntBE(i,3);return backdrop.has(rgb)||!pixels[i+3]?0:rgb;};
function frames(y0,y1){let runs=[],left=-1;
 for(let x=0;x<=width;x++){let ink=false;if(x<width)for(let y=y0;y<y1;y++)if(at(x,y)){ink=true;break;}
  if(ink&&left<0)left=x;if(!ink&&left>=0){let top=y1,bottom=y0;for(let y=y0;y<y1;y++)for(let xx=left;xx<x;xx++)if(at(xx,y)){top=Math.min(top,y);bottom=Math.max(bottom,y);}
   if(bottom-top>=40)runs.push({left,right:x-1,top,bottom});left=-1;}}
 return runs;
}
const poses=[...frames(2,50),...frames(52,99)];
if(poses.length!==26)throw Error(`Expected 26 full Guide poses, got ${poses.length}`);
const atlasWidth=20*poses.length,atlasHeight=56,out=Buffer.alloc(atlasWidth*atlasHeight*4);
for(let frame=0;frame<poses.length;frame++){
 const p=poses[frame];let headLeft=p.right,headRight=p.left;
 for(let y=p.top;y<=p.top+12;y++)for(let x=p.left;x<=p.right;x++)if(at(x,y)){headLeft=Math.min(headLeft,x);headRight=Math.max(headRight,x);}
 const centre=(headLeft+headRight+1)/2;
 const x0=p.left+Math.round((centre-20-p.left)/2)*2,y0=p.bottom-47;
 for(let y=p.top;y<=p.bottom;y++)for(let x=p.left;x<=p.right;x++)if(at(x,y)&&(x<x0||x>=x0+40))throw Error(`Clipped arm in pose ${frame}`);
 for(let y=0;y<28;y++)for(let x=0;x<20;x++){
  const sx=x0+x*2,sy=y0+y*2;
  const rgb=sx>=p.left&&sx<=p.right&&sy>=p.top&&sy<=p.bottom?at(sx,sy):0;
  if(!rgb)continue;
  for(let direction=0;direction<2;direction++){
   const dx=direction===0?19-x:x,i=((direction*28+y)*atlasWidth+frame*20+dx)*4;
   out[i]=rgb>>16;out[i+1]=(rgb>>8)&255;out[i+2]=rgb&255;out[i+3]=255;
  }
 }
}
if(process.argv.includes('--check')){
 if(!readFileSync(outputURL).equals(out))throw Error('Guide atlas needs regeneration');
}else writeFileSync(outputURL,out);
console.log(`Guide: ${poses.length} poses, 20×28 frame, two mirrored directions; original 2× art pixels, transparent background`);
