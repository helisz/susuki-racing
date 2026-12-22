// Short, non-looping particle sheets. They play once over the lifetime of a burst.
module.exports = function (png) {
  const sheets=[]
  function sheet(id,w,h,frames,bright,pixel) {
    png('sprites/'+id,w*frames,h,put=>{
      for(let f=0;f<frames;f++) for(let y=0;y<h;y++) for(let x=0;x<w;x++){
        const p=pixel(x-(w>>1),y-(h>>1),f/frames)
        if(p)put(f*w+x,y,p[0],Math.round(255*Math.min(1,Math.max(0,p[1]))))
      }
    })
    sheets.push({id,file:'sprites/'+id+'.png',frameW:w,frameH:h,pivot:[w>>1,h>>1],
      additive:bright,glow:bright,anims:{play:{frames,row:0,loop:false}}})
  }
  // Billows split into curls and break up at the trailing edge.
  sheet('dust',24,20,9,false,(x,y,t)=>{
    let density=-1
    for(let i=0;i<7;i++){
      const a=i*2.39+t*(i%2?1:-1)*.52
      const u=x-Math.cos(a)*(2+t*5),v=y-Math.sin(a)*(1+t*3.5)+t
      density=Math.max(density,1-Math.hypot(u,v*1.14)/(3.5+2*Math.sin(t*4+i*.52)))
    }
    const grit=Math.sin(23*x+11*y)*Math.sin(7*x-y*4)
    density+=grit*.135
    if(density<.04)return
    return [y<-2?0xf9fbff:density<.26?0xdeddec:y<2?0xb7baca:0x888ba3,(.38+.64*density)*(1-t*.58)]
  })
  sheet('contact',52,52,7,true,(x,y,t)=>{
    const r=Math.hypot(x,y), a=Math.atan2(y,x)
    const ray=Math.max(0,Math.cos(a*7+.32))**8
    const radius=7+10*t+ray*(11+5*Math.sin(3*a))
    if(r>radius||r<t*24)return
    return [r<radius*.65?0xffffff:0xffb562,(1-t)*(1-r/radius)**.46]
  })
  sheet('deflection',64,64,10,true,(x,y,t)=>{
    const r=Math.hypot(x,y),a=Math.atan2(y,x)
    const d=Math.abs(r-(6+19*(1-(1-t)**3)))
    if(d<1.6-t+.5*Math.cos(a*4))return [0x6afff4,1-t*.8]
    if(Math.abs(x*y)<22*(1-t)&&r<30*(1-.45*t))return [0xe8ffff,1-t]
    if(d<4)return [0x28c5ff,.23*(1-t)]
  })
  sheet('sweep',64,64,9,true,(x,y,t)=>{
    const r=Math.hypot(x,y),a=Math.atan2(y,x)
    const tail=(a+1.65-1.6*t)/1.95
    if(tail<0||tail>1)return
    const thick=Math.sin(tail*Math.PI)**.7*(1-t*.6)
    const d=r-(18+7*t+tail*2)
    if(Math.abs(d)<2.4*thick)return [d>0?0xffefcf:0xff473f,.95*(1-t*.65)]
    if(Math.abs(d+4)<thick)return [0xff4821,.67*(1-t)]
  })
  sheet('ripple',84,40,11,true,(x,y,t)=>{
    const r=Math.hypot(x,y*2.2),a=Math.atan2(y*2.2,x)
    const edge=7+33*(1-(1-t)**2)
    const gap=Math.sin(a*9+1.5*t)+Math.cos(a*13)
    if(gap+1.1<t)return
    if(Math.abs(r-edge)<1.9-t)return [0xb7ecff,.88-t*.78]
    if(Math.abs(r-edge*.72)<.95)return [0x68c8ed,.62-t*.55]
  })
  sheet('disc',26,18,6,true,(x,y,t)=>{
    const r=Math.hypot(x,y*1.65),a=Math.atan2(y*1.65,x)-t*Math.PI*2
    if(Math.abs(r-9)<1.4)return [Math.sin(3*a)>.1?0xeaffff:0x26e6ff,1]
    if(Math.abs(r-6)<.9&&Math.cos(a*3)>0)return [0x68fffa,.96]
    if(Math.abs(r-10)<2.8)return [0x16b8ff,.35]
    if(r<3)return [0xd4ffff,1-r/3]
  })
  return sheets
}
