// Normalize a regular RGBA8 PNG sheet using actors.json; no dependencies.
// Usage: node native/tools/import-atlas.mjs fox [games/strata]
import {readFileSync, writeFileSync, renameSync} from 'node:fs';
import {resolve, dirname, sep} from 'node:path';
import {fileURLToPath} from 'node:url';
import {inflateSync} from 'node:zlib';
const id=process.argv[2], root=resolve(process.argv[3]??resolve(dirname(fileURLToPath(import.meta.url)),'../../games/strata'));
const manifest=JSON.parse(readFileSync(resolve(root,'game.json'),'utf8'));
const safe=p=>{const path=resolve(root,p);if(!path.startsWith(root+sep))throw Error('Resource escapes game folder');return path;};
const actors=JSON.parse(readFileSync(safe(manifest.actors),'utf8')).actors;
const a=actors.find(a=>a.id===id);
if(!a||a.rows!==1)throw Error('Choose a regular actor atlas; Guide uses import-guide.mjs [game folder]');
const source=safe(a.path.replace(/\.rgba$/,'.png')), output=safe(a.path);
if(source===output)throw Error('Expected .rgba runtime path');
const png=readFileSync(source);let chunks=[],width,height;
if(png.length>16*1024*1024||!png.subarray(0,8).equals(Buffer.from([137,80,78,71,13,10,26,10])))throw Error('Invalid PNG');
for(let i=8;i<png.length;) {
  const n=png.readUInt32BE(i),tag=png.toString('ascii',i+4,i+8);
  if(i+12+n>png.length)throw Error('Truncated PNG');
  if(tag==='IHDR') {
    width=png.readUInt32BE(i+8);height=png.readUInt32BE(i+12);
    if(png[i+16]!==8||png[i+17]!==6||png[i+20]!==0)throw Error('Expected 8-bit non-interlaced RGBA PNG');
  }
  if(tag==='IDAT')chunks.push(png.subarray(i+8,i+8+n));
  i+=n+12;
}
const [fw,fh]=a.frame,columns=width/fw,rows=height/fh;
if(!Number.isInteger(columns)||!Number.isInteger(rows)||columns*rows!==a.frames||width*height>2*1024*1024)throw Error('PNG dimensions do not match actors.json');
const stride=width*4,raw=inflateSync(Buffer.concat(chunks),{maxOutputLength:(stride+1)*height}),pixels=Buffer.alloc(width*height*4);
if(raw.length!==(stride+1)*height)throw Error('Invalid PNG scanlines');
for(let y=0;y<height;y++) {
  const filter=raw[y*(stride+1)];
  for(let x=0;x<stride;x++) {
    let z=raw[y*(stride+1)+1+x],left=x>=4?pixels[y*stride+x-4]:0,up=y?pixels[(y-1)*stride+x]:0,corner=y&&x>=4?pixels[(y-1)*stride+x-4]:0;
    if(filter===1)z+=left;
    else if(filter===2)z+=up;
    else if(filter===3)z+=Math.floor((left+up)/2);
    else if(filter===4){const p=left+up-corner,pa=Math.abs(p-left),pb=Math.abs(p-up),pc=Math.abs(p-corner);z+=pa<=pb&&pa<=pc?left:pb<=pc?up:corner;}
    else if(filter!==0)throw Error('Invalid PNG filter');
    pixels[y*stride+x]=z&255;
  }
}
const atlas=Buffer.alloc(fw*fh*a.frames*4);
for(let f=0;f<a.frames;f++)for(let y=0;y<fh;y++) {
  const start=((Math.floor(f/columns)*fh+y)*width+(f%columns)*fw)*4;
  pixels.copy(atlas,(f*fw*fh+y*fw)*4,start,start+fw*4);
}
const temporary=output+'.'+process.pid+'.tmp';
writeFileSync(temporary,atlas);renameSync(temporary,output);
console.log(id+': '+a.frames+' frames, '+fw+'x'+fh+', '+atlas.length+' bytes');
