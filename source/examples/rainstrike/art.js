const fs = require('node:fs'), z = require('node:zlib');
process.chdir(__dirname);
fs.mkdirSync('art/sprites',{recursive:true});
function png(name,w,h,draw) {
  const b = Buffer.alloc((w*4+1)*h), header = Buffer.alloc(13);
  function put(x,y,c,opacity=255) {
    if(x<0||x>=w||y<0||y>=h) return;
    b.writeUInt32BE(c*256+opacity,y*(w*4+1)+x*4+1);
  }
  draw(put);
  const u=n=>{const a=Buffer.alloc(4);a.writeUInt32BE(n);return a};
  function chunk(k,data) {
    const d=Buffer.concat([Buffer.from(k),data]);
    return Buffer.concat([u(data.length),d,u(z.crc32(d))]);
  }
  header.set([...u(w),...u(h),8,6]);
  fs.writeFileSync('art/'+name+'.png', Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),
    chunk('IHDR',header),chunk('IDAT',z.deflateSync(b)),chunk('IEND',Buffer.alloc(0))]));
}
// Native horizontal slices. One texel = one world pixel. Only trim at load time.
const ink=0x101827,black=0x090f1a,steel=0x537083,edge=0x9eb7b5,gun=0x2a3949,
  brass=0xe29b49,cream=0xe7d8b7,verm=0xc84a33,teal=0x286e70,glass=0x28455d,
  mint=0x65ffcf,ice=0x5ddcff,red=0xff3755,amber=0xffbe56,lemon=0xffedb5,lilac=0xc375ff
const lights=[mint,ice,red,amber,lemon,lilac],objects=[]
let seed=178
const rnd=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/4294967296)
function stack(id,w,h,count,solid,body,frames=1){
  const files=[]
  for(let f=0;f<frames;f++){
    const name=id+f
    files.push(name+'.png')
    png(name,w*count,h,put=>{
      function box(x,y,a,s,d,n,col){
        x=Math.round(x);y=Math.round(y);a=Math.round(a)
        const glow=lights.includes(col)
        for(let k=a;k<a+n;k++)for(let j=y;j<y+d;j++)for(let i=x;i<x+s;i++){
          if(k<0||k>=count||i<0||j<0||i>=w||j>=h)continue
          const v=glow?0:Math.floor(rnd()*11)-5
          put(i+k*w,j,col+v*0x010101)
        }
      }
      function drum(x,y,a,r,n,col){
        for(let j=-r;j<=r;j++){
          const dx=Math.floor(Math.sqrt(r*r-j*j))
          box(x-dx,y+j,a,dx*2+1,1,n,col)
        }
      }
      body(box,drum,f)
    })
  }
  objects.push({id,w,h,count,view:192,pos:[0,0],solid,shadowSlice:1,lightScale:1,
    loop:1,fps:10,rate:1,parts:[],paints:[{emissive:lights.map(c=>[c>>16,(c>>8)&255,c&255]),blink:[],parts:[],frames:files}]})
}
for(const [id,coat] of [['runner',0xf89324],['local',0x328386],['visitor',0xb34b77],['idle',0xf89324]]){
  stack(id,22,26,34,null,(b,d,f)=>{
    const step=id==='idle'?0:Math.sin(f*Math.PI/4),z=Math.round(Math.abs(step))
    for(const dir of [-1,1]){
      const x=11+dir*3,y=12+step*dir*5
      const lift=step*dir>0?Math.round(Math.abs(step)*2):0
      b(x-2,y-2,lift,5,7,3,ink);b(x-2,y+3,lift+1,5,2,1,edge)
      for(let j=2;j<=13;j++)b(x-2,10+step*dir*5*(14-j)/12,j+lift,5,5,1,j===7?steel:gun)
      b(x-2,(y+12)/2+2,8,4,1,2,black)
    }
    d(11,12,12+z,6,9,coat);d(11,12,14+z,6,2,ink);d(11,12,21+z,5,3,coat)
    b(10,17,15+z,2,1,6,ink);b(12,17,19+z,3,1,1,cream)
    for(const dir of [-1,1]){
      const x=11+dir*6
      for(let j=0;j<9;j++)d(x,12-step*dir*(9-j)*.46,14+j+z,2,1,j<2?ink:j===6?cream:coat)
    }
    b(7,4,15+z,9,4,8,ink);b(8,4,18+z,7,1,2,ice)
    d(11,12,22+z,5,2,verm);d(11,12,24+z,5,6,ink);d(11,12,30+z,4,2,gun)
    b(7,15,26+z,9,3,3,black);b(8,17,27+z,7,1,1,id==='local'?amber:ice)
    for(const x of [6,16])b(x,11,26+z,1,4,3,steel)
    b(8,10,31+z,6,1,1,edge)
  },id==='idle'?1:8)
}
stack('guard',40,6,12,null,b=>{
  for(const z of [1,6,11])b(0,2,z,40,2,1,z===11?edge:steel)
  b(0,1,0,3,4,12,gun);b(0,1,10,3,4,2,brass)
})
stack('lamp',16,16,42,5,(b,d)=>{
  d(8,8,0,6,4,gun);d(8,8,4,3,26,steel)
  for(const z of [5,13,28,37])d(8,8,z,4,2,ink)
  d(8,8,30,3,6,amber);d(8,8,35,3,1,lemon);d(8,8,38,2,3,brass)
})
stack('console',24,18,29,[10,7],b=>{
  b(1,1,0,22,16,3,ink);b(3,3,3,18,12,22,steel)
  b(2,1,11,20,16,16,gun);b(4,16,14,16,1,10,black)
  for(let i=0;i<6;i++)b(6+2*i,17,16,1,1,2+i%4,mint)
  b(3,1,26,18,16,2,edge);b(7,7,28,10,4,1,mint)
})
stack('cargo',32,28,25,[16,14],b=>{
  b(0,0,0,32,28,24,gun);b(1,1,2,30,26,22,steel)
  for(const x of [1,8,22,29])b(x,0,1,2,28,24,ink)
  for(const z of [0,20])b(0,0,z,32,28,2,ink)
  b(11,26,12,9,2,5,cream);b(12,27,15,5,1,1,verm);b(11,1,24,9,25,1,brass)
})
stack('bench',60,19,17,[29,9],b=>{
  for(const x of [4,52])b(x,1,0,4,16,10,gun)
  for(let j=0;j<4;j++)b(0,2+j*4,9,60,3,2,0xa55337)
  b(0,1,11,60,3,6,steel);b(2,3,15,56,1,1,ice)
})
stack('rail',80,45,9,null,b=>{
  b(0,0,0,80,45,3,ink)
  for(let x=0;x<80;x+=8)b(x,1,3,4,43,2,gun)
  for(let y of [2,10,33,42]){b(0,y,5,80,2,3,steel);b(0,y,8,80,1,1,y===42?ice:edge)}
})
// Rounded aluminium railcars, ribbed side panels and recessed doors.
stack('metro',152,40,46,null,(b,d)=>{
  for(let x of [23,117])b(x-6,5,0,22,30,6,ink)
  for(let z=4;z<42;z++){
    const r=Math.max(0,Math.abs(z-24)-12)
    for(let y=1;y<39;y++){
      const n=Math.max(0,Math.abs(y-20)-13)
      const off=2+Math.floor(n*n/8+r*r/14)
      b(off,y,z,152-2*off,1,1,z<8?gun:z===15||z===35?verm:z<18?0x8a9e97:cream)
    }
  }
  for(const y of [0,38]){
    for(let x=15;x<134;x+=14){
      b(x,y,20,12,2,13,ink);b(x+1,y,21,10,2,11,glass)
      b(x+2,y,23,8,2,8,x%3===0?mint:0x5fa999);b(x+1,y,27,10,2,1,gun)
    }
    for(const x of [31,99])for(const a of [x,x+9]){
      b(a,y,9,9,2,26,ink);b(a+1,y,10,7,2,23,steel);b(a+2,y,20,5,2,10,lemon)
    }
  }
  for(const x of [1,148]){
    b(x,7,21,3,26,13,ink);b(x,8,22,3,24,10,glass);b(x,19,22,3,2,10,gun)
    for(const y of [8,29])b(x,y,11,3,3,3,x===1?lemon:red)
  }
  for(const x of [18,61,103]){
    b(x,9,41,28,22,4,steel);b(x+2,11,44,24,18,1,ink)
    for(let i=0;i<11;i++)b(x+3+i*2,12,45,1,16,1,gun)
  }
})
stack('taxi',64,30,21,null,(b,d)=>{
  for(let i=0;i<11;i++){
    const w=2+Math.abs(5-i)
    b(w,2,i,64-w*2,26,1,i<4?ink:i===7?verm:brass)
  }
  for(let i=0;i<10;i++)b(10+i,4+i*.3,11+i,38-1.6*i,22-i*.6,1,i<8?glass:brass)
  for(const y of [4,22]){b(3,y,5,3,4,2,red);b(58,y,5,3,4,2,lemon)}
  for(const x of [14,49])for(const y of [2,26]){
    d(x,y,1,3,6,gun);d(x,y,1,3,1,ice)
  }
  b(26,12,20,8,5,1,amber)
})
stack('ferry',131,44,41,null,(b,d)=>{
  for(let y=0;y<44;y++){
    const x=Math.floor((y-22)**2/22)
    b(3,y,0,126-x,1,9,teal);b(2,y,9,128-x,1,3,cream);b(2,y,12,128-x,1,1,verm)
  }
  b(11,4,13,85,36,14,cream)
  for(let i=0;i<10;i++)b(14+i*8,3,17,6,38,7,i%3===0?amber:glass)
  b(9,2,27,90,40,3,gun);b(53,10,30,33,24,9,cream)
  for(let x of [56,65,74])b(x,9,32,7,26,5,glass)
  b(50,8,39,39,28,2,verm);d(25,22,30,5,10,ink)
})

for(const [id,neon] of [['tower',ice],['hotel',red]]){
  stack(id,76,58,139,[36,27],(b,d)=>{
    b(3,3,0,70,52,119,gun)
    for(let i=0;i<8;i++){
      const z=4+i*14
      b(2,2,z,72,54,3,ink)
      for(let j=0;j<7;j++){
        const colour=rnd()<.25?(j%2?0xc68a50:0x649baf):glass
        b(6+j*9,2,z+4,7,54,8,colour)
        if(rnd()<.19)b(6+j*9,1,z+9,7,56,1,amber)
      }
      for(let j=0;j<5;j++)b(2,6+j*9,z+5,72,7,7,rnd()<.26?0x9a6d54:glass)
      b(3,2,z+10,70,54,1,ink)
    }
    for(let x of [3,67])for(let y of [2,51]){
      b(x,y,0,5,5,122,steel);b(x+2,y,25,1,5,87,neon)
    }
    b(0,0,119,76,58,4,ink);b(1,1,123,74,56,2,steel)
    b(9,8,125,37,34,8,gun)
    for(let j=0;j<8;j++)b(11+j*4,11,133,2,28,1,steel)
    d(61,14,124,3,13,gun);d(61,14,137,2,2,red)
  })
}
for(const [id,neon] of [['shop',red],['booth',mint]]){
  stack(id,90,54,62,[42,25],(b,d)=>{
    b(2,2,0,86,44,47,gun);b(3,1,5,84,46,34,ink)
    for(let i=0;i<7;i++){
      b(6+i*11,0,14,9,48,21,i%2?0xd58148:0xb84d35)
      b(6+i*11,46,21,9,2,1,amber);b(6+i*11,47,31,9,1,2,lemon)
    }
    for(const x of [2,84])b(x,1,0,4,48,48,steel)
    b(2,44,1,86,10,14,0x623830);b(1,44,14,88,10,2,cream)
    for(let i=0;i<10;i++)d(7+i*8,49,16,2,2+i%4,i%2?verm:steel)
    b(0,0,40,90,54,6,ink);b(0,0,46,90,54,2,neon)
    b(1,1,48,88,52,2,steel)
    for(let k=0;k<8;k++)b(3,3+k*6,50,84,3,2,id==='shop'?verm:teal)
    b(8,9,51,24,17,7,gun)
    for(let i=0;i<5;i++)b(10+i*4,10,58,2,14,1,edge)
    for(let x of [10,43,78]){
      d(x,50,27,3,11,verm);d(x,50,29,3,6,amber);d(x,50,37,1,5,ink)
    }
  })
}
for(let n=0;n<3;n++)stack('arc'+n,27,29,43,[12,14],(b,d,f)=>{
  const neon=[red,ice,lilac][n]
  b(1,1,0,25,24,42,ink);b(2,1,42,23,24,1,steel)
  b(4,24,21,19,1,14,glass)
  for(let i=0;i<5;i++)b(6+i*3,25,23,2,1,2+(i*3+n+f)%9,neon)
  b(1,25,36,25,2,4,neon);b(0,20,16,27,9,4,steel)
  b(5,26,20,2,2,4,red);b(16,26,20,5,1,1,lemon)
  for(let x of [0,26])b(x,1,1,1,22,41,0x753158)
  b(12,25,10,4,1,3,amber)
},4)
stack('palm',50,50,56,6,(b,d)=>{
  d(25,25,0,12,8,gun);d(25,25,8,13,2,teal);d(25,25,10,11,1,ink)
  d(25,25,10,3,28,0x6b4037)
  for(let i=0;i<39;i++){
    const a=2.4*i,r=8+rnd()*14
    for(let k=0;k<r;k++){
      const x=25+k*Math.cos(a),y=25+k*Math.sin(a),z=18+i*.72+11*Math.sin(k/r*2.7)
      d(x,y,z,k>r-3?1:2,2,[0x378160,0x247565,0x69ac67,0x418268][i%4])
      if(i%5===0&&k>r-2)d(x,y,z+1,1,2,i%2?red:cream)
    }
  }
})
stack('arch',100,64,78,[49,30],(b,d)=>{
  b(1,1,0,98,62,7,steel);b(2,3,7,96,58,36,teal)
  for(let x=2;x<100;x+=12){
    b(x,1,6,9,62,34,0x2d8079)
    b(x+3,62,16,2,1,17,0x79ce97)
    b(x,2,39,9,60,1,mint)
  }
  for(let y=2;y<62;y++){
    const h=Math.round(Math.sqrt(900-(y-32)**2))
    b(0,y,42,100,1,h+1,0x367373);b(0,y,42+h,100,1,1,0x53958c)
    for(let x=0;x<=96;x+=24)b(x,y,42+h,3,1,2,edge)
  }
  b(2,31,73,96,2,2,mint)
})
stack('mast',32,32,89,10,(b,d)=>{
  d(16,16,0,13,9,steel);d(16,16,9,7,36,gun);d(16,16,45,3,43,steel)
  for(const z of [21,44,63,82])d(16,16,z,5,3,red)
  b(1,15,51,30,3,3,cream);b(3,14,53,2,5,11,red);b(26,14,53,2,5,11,red)
})
stack('seat',15,15,15,6,(b,d)=>{d(7,7,0,5,2,steel);d(7,7,2,2,10,gun);d(7,7,12,6,3,verm)})
stack('grate',30,20,2,null,b=>{b(0,0,0,30,20,1,ink);for(let i=1;i<30;i+=4)b(i,0,1,2,20,1,steel)})
stack('post',10,10,17,4,(b,d)=>{d(5,5,0,4,14,steel);d(5,5,12,4,3,ice);d(5,5,15,3,2,ink)})
stack('table',34,30,17,14,(b,d)=>{d(17,15,0,8,2,gun);d(17,15,2,4,12,steel);d(17,15,13,14,2,brass);d(17,15,15,12,1,cream);d(18,16,16,3,1,verm)})
require('./fighters')(stack)
fs.writeFileSync('art/objects.json',JSON.stringify({refs:[],background:[8,14,26],objects}))
png('sprites/spark',3,3,put=>{for(let i=0;i<3;i++){put(1,i,0xffffff);put(i,1,0xffffff)}})
png('sprites/blood',3,3,put=>{put(1,0,0xff8790);put(1,1,0xffffff);put(2,1,0xdd9555);put(1,2,0xec6a5a)})
const blood={id:'blood',file:'sprites/blood.png',frameW:3,frameH:3,pivot:[1,1],additive:false,glow:false,anims:{loop:{frames:1,row:0,loop:true}}}
fs.writeFileSync('art/sprites/sprites.json',JSON.stringify({sheets:[...require("./impact-art")(png),blood,{id:'spark',file:'sprites/spark.png',frameW:3,frameH:3,pivot:[1,1],additive:true,glow:true,anims:{loop:{frames:1,row:0,loop:true}}}]}))
console.log(objects.length,'Rainstrike stacks')
