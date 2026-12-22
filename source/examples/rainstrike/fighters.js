// Bake articulated poses directly into Susuki horizontal slices.
// Local +Y is forward, Z up. Targets are in the same space as the feet.
const pi = Math.PI, sin = Math.sin, cos = Math.cos
const add = (a,b) => a.map((v,i)=>v+b[i])
const sub = (a,b) => a.map((v,i)=>v-b[i])
const mul = (a,k) => a.map(v=>v*k)
const dot = (a,b) => a.reduce((s,v,i)=>s+v*b[i],0)
const unit = a => mul(a,1/Math.max(.001,Math.sqrt(dot(a,a))))
const mix = (a,b,t) => add(a,mul(sub(b,a),t))
const smooth = t => t*t*(3-2*t)
const sat = t => Math.max(0, Math.min(1,t))
// Project the pole vector onto the bend plane for a two-link arm or leg.
function bend(a,b,pole,len) {
  const d=sub(b,a), axis=unit(d), normal=unit(sub(pole,mul(axis,dot(pole,axis))))
  return add(mix(a,b,.5),mul(normal, Math.sqrt(Math.max(0,len*len-dot(d,d)/4))))
}
// pelvis Y,Z, spine pitch, twist, left and right hands, left and right ankles
const ready = [0,19,.17,-.35, -6,14,30, 6,9,32, -5,7,2, 5,-7,2]
const recoil = [-2,16,-.06,.55, -10,3,24, 4,12,32, -6,8,2, 6,-8,2]
const jab = [3,18,.38,-.88, 0,28,30, 6,6,30, -5,12,2, 4,-6,3]
const cross = [4,18,.4,.99, -5,7,29, 1,29,31, -6,10,2, 5,-3,4]
const coil = [0,15,.34,-.88, -3,15,28, 10,-6,19, -6,9,2, 6,-9,2]
const block = [-1,17,.22,-.12, -3,12,36, 3,12,34, -6,6,2, 5,-9,2]
const clips = {
  grapple: [[0,ready],[.14,[2,16,.48,.1, -6,23,26,6,23,27,-6,9,2,6,-5,2]],
    [.32,[0,12,.54,-.81, -7,16,24,7,10,26,-6,8,2,6,-9,2]],
    [.52,[0,18,.28,-.35,-5,10,36,6,11,38,-5,8,2,6,-7,2]],
    [.73,[3,14,1.08,.54,-5,24,15,4,25,11,-7,12,2,7,-4,3]],
    [.88,[2,13,.83,.43,-6,16,10,6,20,7,-6,10,2,7,-7,2]],[1,ready]],
  // Hands, ankles and spine follow the same somersault as the root in combat.rs.
  tossed: [[0,ready],[.18,[0,17,.47,0,-6,14,23,6,14,25,-5,5,2,6,-6,2]],
    [.34,[0,18,1.12,0,-10,17,13,9,18,19,-6,-12,7,4,-17,13]],
    [.48,[0,20,1.84,0,-12,14,8,9,17,9,-7,-13,28,5,-18,24]],
    [.66,[0,26,3.10,0,-13,7,10,10,12,12,-5,6,44,5,-9,41]],
    [.84,[0,16,4.14,0,-10,-15,11,12,-8,6,-8,16,29,6,17,21]],
    [1,[0,4,1.5*pi,0,-12,-6,2,12,-14,2,-8,20,2,6,18,2]]],
  jab: [[0,ready],[.18,recoil],[.36,jab],[.45,jab],[.72,coil],[1,ready]],
  cross: [[0,ready],[.18,coil],[.36,cross],[.45,cross],[.8,recoil],[1,ready]],
  palm: [[0,ready],[.25,[-3,13,.4,.55,-8,0,18,6,10,26,-5,9,2,5,-10,2]],
    [.45,[5,20,.17,-.7,1,25,36,9,9,26,-4,13,2,4,0,4]],
    [.55,[6,21,.14,-.6,0,24,39,9,8,28,-4,14,2,5,0,4]],[1,ready]],
  kick: [[0,ready],[.22,[-1,16,.22,-1.1,-3,14,26,10,-8,26,-4,4,2,9,-7,8]],
    [.36,[1,21,-.37,-.5,-11,6,31,9,-8,23,-3,3,2,17,5,18]],
    [.455,[3,22,-.69,.55,-14,-9,26,8,4,31,-3,3,2,1,25,31]],
    [.55,[3,21,-.49,1.3,-7,-13,23,2,12,31,-3,3,2,-17,13,27]],
    [.76,[1,16,.26,.84,-8,1,23,6,10,28,-4,5,2,-2,10,3]],[1,ready]],
  deflect: [[0,ready],[.18,[0,18,.08,.54,-10,1,24,-6,17,34,-6,9,2,5,-7,2]],
    [.46,[-2,18,-.12,.64,-4,8,27,17,10,34,-6,9,2,6,-9,2]],[1,block]],
  dodge: [[0,ready],[.22,[2,11,.93,-.7,-8,18,10,8,-3,16,-6,13,2,6,-8,3]],
    [.55,[3,9,1,.4,-9,3,12,6,16,12,-4,-11,3,5,14,2]],
    [.78,[2,14,.64,.65,-8,1,17,5,17,23,-4,-8,4,5,11,2]],[1,ready]],
  hurt: [[0,ready],[.18,[-3,17,-.69,.64,-13,-5,33,13,-5,27,-5,8,2,6,-8,2]],
    [.57,[-4,13,.64,-.25,-3,11,21,5,10,18,-5,6,2,6,-12,2]],[1,ready]],
  down: [[0,ready],[.2,[-2,17,-.85,.3,-14,0,28,13,3,26,-6,14,5,6,6,9]],
    [.55,[0,5,-1.54,0,-13,-7,3,12,-14,3,-8,17,8,6,15,10]],
    [.72,[0,7,-1.35,0,-13,-8,4,12,-14,4,-8,18,4,6,16,5]],
    [1,[0,4,-1.57,0,-12,-6,2,12,-14,2,-8,20,2,6,18,2]]],
  wind: [[0,ready],[.65,coil],[1,[-3,15,.19,-1.12,-4,14,27,9,-10,27,-6,9,2,6,-10,2]]],
  hook: [[0, null],[.18,[2,17,.36,-.4,-5,12,28,17,11,31,-6,10,2,5,-8,3]],
    [.36,cross],[.5,[4,17,.45,1.33,-7,2,26,-10,19,29,-5,11,2,5,-4,3]],[1,ready]]
}
clips.hook[0][1] = clips.wind.at(-1)[1]
function pose(id,t) {
  const k=clips[id]
  if(k) {
    const j=k.findIndex(([end],i)=>i>0&&end>=t), [a,A]=k[j-1], [b,B]=k[j]
    return mix(A,B,smooth((t-a)/(b-a)))
  }
  const r=ready.slice(), v=sin(2*pi*t), h=cos(2*pi*t)
  r[1]+=v;r[3]+=.12*h;r[6]+=v*2;r[9]+=v
  return r
}

// The root travels 52 (walk) or 92 (sprint) local pixels per two steps.
// Each row is one frame, starting at left heel contact. The stance section
// cancels root travel. Recovery traces a separate path under the knee.
// Swing samples are [forward, ankle lift, toe angle].
const walking = [
  [-15,4.7,-.85],[-14,6,-1.03],[-11,7,-1.07],[-7,7,-.94],
  [-2.5,6.6,-.7],[2,6,-.43],[6.3,5.4,-.17],[10,4.6,.08],
  [12.4,3.8,.24],[13.2,3.1,.34],[12.7,2.4,.31]
]
const running = [
  [-15.5,5.9,-1.28],[-16.4,8,-1.42],[-16.6,10.6,-1.5],
  [-15.1,13,-1.51],[-13,14.4,-1.48],[-10.4,15.2,-1.37],
  [-7.3,15.1,-1.26],[-4.0,14.6,-1.17],[-1,13.7,-1.1],
  [2.4,12.6,-1.01],[5.5,11.3,-.82],[8.6,10,-.58],
  [11.4,8.6,-.34],[13.6,7.2,-.12],[14.2,5.9,.05],
  [13.7,4.5,.14],[12,3,.19]
]
function ankle(run,f){
  if(run){
    if(f>6)return running[f-7]
    return [9.5-f*92/24, [2,2,2,2,2,2.6,4][f], [.12,0,0,0,0,-.18,-.67][f]]
  }
  if(f>12)return walking[f-13]
  return [11-f*52/24, f===12?3.4:f===11?2.45:2,
    f===0?.19:f===12?-.44:f===11?-.13:0]
}
function locomotion(run,f){
  const cycle=2*pi*f/24
  const drive=cos(cycle+.16)
  const z=(run ? [19.9,18.3,17.1,16.7,17,17.9,19,20.2,21.2,21.7,21.6,21]
               : [18.8,18.3,18.4,18.9,19.5,20,20.5,20.6,20.5,20.3,20,19.4])[f%12]
  const pitch=run?.54+.055*sin(2*cycle):.13+.024*sin(2*cycle)
  const twist=drive*(run?.40:.25)
  const pose=[0,z,pitch,twist,0,0,0,0,0,0]
  for(const s of [-1,1]){
    const [y,h]=ankle(run,(f+(s>0?12:0))%24)
    pose.push(s*(run?2.45:3),y,h)
  }
  return pose
}

function draw(box,drum,id,f,rival,frames){
  const run=id==='sprint', moving=run||id==='stride'
  const t=f/(moving||id==='ready'?frames:frames-1)
  const p=moving?locomotion(run,f):pose(id,t)
  if(rival && id==='kick' && f<3){
    const from=clips.wind.at(-1)[1]
    p.splice(0,16,...mix(from,p,smooth(f/3)))
  }
  const [hipY,z,pitch,yaw]=p
  const cycle=t*2*pi
  const sway=moving?-(run?.58:1.04)*sin(cycle+.23):0
  const hips=[sway,hipY,z], up=[0,sin(pitch),cos(pitch)]
  const right=[cos(yaw),sin(yaw)*cos(pitch),-sin(yaw)*sin(pitch)]
  const body=(h,x=0)=>add(add(hips,mul(up,h)),mul(right,x))
  const ink=0x101222, boot=0x181a2b, belt=0x393952, armor=rival?0xb53439:0x284066
  const coat=rival?0xf06a4b:0x30446d, seam=rival?0xfabf79:0x6a9cbd
  const wrap=rival?0x482337:0xde2045, metal=rival?0xf09a50:0x91bec8
  const glow=rival?0xffbe56:0x65ffcf
  function ball([x,y,z],r,c){
    for(let i=-Math.floor(r);i<=r;i++)
      drum(x+32,y+36,z+i,Math.floor(Math.sqrt(r*r-i*i)),1,c)
  }
  function line(a,b,r,c,tip=r){
    const steps=Math.ceil(Math.max(1,...sub(a,b).map(Math.abs)))
    for(let i=0;i<=steps;i++)ball(mix(a,b,i/steps),r+(tip-r)*i/steps,c)
  }
  for(const s of [-1,1]){
    const i=s<0?10:13, foot=p.slice(i,i+3)
    const hip=moving?add(hips,[s*3,-s*(run?1.34:1.18)*cos(cycle),0]):body(0,s*3)
    const knee=bend(hip,foot,[s*(moving?.10:.38),1,.48],10.7)
    line(hip,knee,4.2,rival?0x423043:0x20243c,3.2)
    line(knee,foot,2.9,boot,2)
    line(knee,mix(knee,foot,.5),3,armor,2.6)
    ball(mix(knee,foot,.6),2.6,metal)
    if(moving){
      const theta=ankle(run,(f+(s>0?12:0))%24)[2]
      const toe=add(foot,[s*.48,3.7*cos(theta),3.7*sin(theta)])
      toe[2]=Math.max(1.65,toe[2])
      line(foot,toe,2.36,ink,1.98)
      line(add(foot,[0,0,-1.45]),add(toe,[0,0,-1.35]),.95,belt)
    }else line(foot,add(foot,[s,3,foot[2]>17?2:0]),2.4,ink)
    if(foot[2]>16 && id==='kick'){
      line(mix(knee,foot,.48),foot,2.75,metal,2.4)
      ball(foot,2.65,glow)
    }
  }
  line(hips,body(11),5,armor,6.6)
  line(body(5),body(12),5,coat,6.2)
  line(body(12,-5),body(12,5),4,coat)
  line(body(2),body(3),5.7,ink)
  if(!rival)ball(body(3),5.96,wrap)
  ball(body(3,5),1.6,metal)
  line(body(6,-4),body(13,5),1.7,belt)
  for(const s of [-1,1]){
    const i=s<0?4:7, shoulder=body(12,6*s)
    let hand=p.slice(i,i+3), elbow
    if(moving){
      // Arm lengths stay fixed. Opposite shoulder leads at heel strike.
      const pump=s*cos(cycle-.04)
      const upper=run?-.46+.97*pump:-.16+.54*pump
      const lower=upper+(run?1.55+.18*pump:.54+.20*pump)
      elbow=add(shoulder,[s*1.6,9*sin(upper),-9*cos(upper)])
      hand=add(elbow,[-s*(1.6+1.6*pump),8.5*sin(lower),-8.5*cos(lower)])
    }else elbow=bend(shoulder,hand,[s*.63,-.43,-1],9)
    line(shoulder,elbow,3.6,coat,2.7)
    ball(shoulder,3.8,armor)
    line(shoulder,mix(shoulder,elbow,.24),3.7,seam,3.3)
    line(elbow,hand,2.9,ink,2.2)
    line(mix(elbow,hand,.21),mix(elbow,hand,.76),3,metal,2.4)
    ball(mix(elbow,hand,.82),2.4,wrap)
    ball(hand,2.7,boot)
    // A segmented energy ring follows the leading hand through the wind-up.
    if(rival && s>0 && ['wind','hook','stride','ready'].includes(id)){
      const radius=id==='wind'||id==='hook'?7:5
      for(let j=0;j<24;j++){
        const a=j*pi/12
        ball(add(hand,[2.8+radius*cos(a),1.6* sin(a),radius*sin(a)]),1.2,j%6<4?glow:ink)
      }
    }
    if(!rival && s>0)ball(add(hand,[1.5,1.5,1.2]),1.65,glow)
    if(rival && id==='wind' && s>0)ball(hand,2.9,glow)
  }
  const neck=body(15), head=moving?add(neck,[0,run?1.6:.6,5.8]):body(21)
  if(!rival){
    let last=neck
    const wave=2*pi*t, sweep=id==='kick'?sin(pi*t)*14:0
    for(let i=1;i<=16;i++){
      const point=add(neck,[i*.42+sin(i*.46-wave)*1.6+sweep*i/16,
        -i*1.35, -i*(id==='stride'?.13:.49)+sin(i*.45-wave)*2])
      if(moving){
        const lag=i*.37-wave*2
        point[0]=neck[0]+i*.19+sin(i*.33-wave)*i*.12
        point[1]=neck[1]-i*(run?1.83:1.49)
        point[2]=neck[2]-i*(run?.08:.36)+i*.16*sin(lag)-.6*sin(i*.27-wave)
      }
      point[2]=Math.max(1,point[2])
      line(last,point,2.4-i*.09,i<10?wrap:0xfa3852)
      last=point
    }
  }
  ball(head,5.9,rival?0x30202d:ink)
  ball(add(head,[0,-1,1]),5.1,rival?0x633140:0x243556)
  ball(add(head,[0,4,0]),4,rival?0xfadaba:0x11192c)
  const visor=add(head,[0,7,.6])
  line(add(visor,[-3,0,0]),add(visor,[3,0,0]),1,ink)
  for(const s of [-1,1]){
    ball(add(head,[5*s,0,0]),1.45,metal)
    line(add(visor,[s,1,0]),add(visor,[s*2.7,1,.6]),.73,glow)
  }
  ball(neck,5.8,wrap)
  if(!rival)ball(add(neck,[0,-5,1]),1.2,0xff3755)
  // Two tapered trails on the sweeping foot, only around contact.
  if(id==='kick' && f>=4 && f<=6){
    let tip=p.slice(13)
    for(let i=1;i<=11;i++){
      const prev=pose(id,t-i*.012).slice(13)
      line(tip,prev,i<5?1:0,i<8?glow:0x569dbc)
      tip=prev
    }
  }
}
module.exports = stack => {
  for(const rival of [false,true]){
    const list=rival?['ready','stride','wind','hook','kick','tossed','hurt','down']:
      ['ready','stride','sprint','jab','cross','palm','kick','deflect','dodge','grapple','hurt','down']
    for(const id of list){
      const frames=id==='sprint'||id==='stride'?24:id==='grapple'||id==='tossed'?18:12
      stack((rival?'oni_':'shin_')+id,64,72,50,null,
        (box,drum,f)=>draw(box,drum,id,f,rival,frames),frames)
    }
  }
}
