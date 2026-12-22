// The shared player initialises WebAssembly. Aegean Rally also needs its
// garage pack at startup and loads car, road and engine data on demand.
const game = document.querySelector("#game"), status = document.querySelector("#status");
let raceFiles
async function download({url,length},signal,progress){
 const response=await fetch(url,{signal})
 if(!response.ok)throw Error("Download failed "+response.status)
 const data=new Uint8Array(length),reader=response.body.getReader()
 let offset=0
 for(;;){
  const {done,value}=await reader.read()
  if(done)break
  data.set(value,offset)
  offset+=value.length
  progress(value.length)
 }
 if(offset!==length)throw Error("Incomplete download")
 return data
}
function meter(label,total){
 let loaded=0
 return count=>{
  loaded+=count
  const text="AEGEAN RALLY · Loading "+label+" "+Math.floor(loaded*100/total)+"%"
  if(status.textContent!==text)status.textContent=text
 }
}

// Retain the current grid only. Hashed URLs let the browser reuse other
// stages without keeping every compressed sheet in JavaScript memory.
const readyFiles=new Map()
let grid
window.virajRaceBytes=name=>readyFiles.get(name)
window.virajRaceReady=(route,player,a,b,c)=>{
 if(route===255){
  if(grid){
   grid.request.abort()
   grid=null
   status.textContent=""
  }
  return true
 }
 if(grid && grid.route===route && grid.player===player &&
    grid.a===a && grid.b===b && grid.c===c)return grid.ready
 grid?.request.abort()
 const job=grid={route,player,a,b,c,request:new AbortController(),ready:false}
 const required=new Set(["route"+route,"engine"+player])
 for(const id of [player,a,b,c])if(id!==255)required.add("car"+String(id).padStart(2,"0"))
 for(const name of readyFiles.keys())if(!required.has(name))readyFiles.delete(name)
 const missing=[...required].filter(name=>!readyFiles.has(name))
 if(!missing.length){
  status.textContent=""
  return job.ready=true
 }
 const progress=meter("stage",missing.reduce((n,key)=>n+raceFiles[key].length,0))
 progress(0)
 Promise.all(missing.map(async name=>{
  const data=await download(raceFiles[name],job.request.signal,
   count=>{if(grid===job && !job.failed)progress(count)})
  if(grid===job)readyFiles.set(name,data)
 })).then(()=>{
  if(grid!==job)return
  job.ready=true
  status.textContent=""
 }).catch(error=>{
  if(grid!==job)return
  job.failed=true
  job.request.abort()
  console.warn(error)
  status.textContent="AEGEAN RALLY · Stage download failed · Press R to retry"
 })
 return false
}
addEventListener("keydown",event=>{
 if(grid?.failed && event.code==="KeyR"){
  event.stopImmediatePropagation()
  grid=null
 }
},true)
let engine, ctx
function enable(){
 if(ctx){
  if(ctx.state==="suspended")ctx.resume().catch(console.warn)
  return
 }
 ctx=new AudioContext()
 const master=ctx.createGain(), music=ctx.createGain()
 music.gain.value=0
 const bed=ctx.createGain()
 bed.connect(ctx.destination)
 music.connect(bed)
 const intercom=ctx.createGain()
 intercom.connect(ctx.destination)
 let voiceGain=1,currentCall
 window.virajSpeak=samples=>{
  const now=ctx.currentTime
  currentCall?.stop()
  currentCall=null
  if(!samples.length){
   bed.gain.setTargetAtTime(1,now,.055)
   return
  }
  const call=ctx.createBufferSource()
  call.buffer=ctx.createBuffer(1,samples.length,24000)
  call.buffer.getChannelData(0).set(samples)
  call.connect(intercom)
  bed.gain.setTargetAtTime(1-.43*voiceGain,now,.018)
  currentCall=call
  call.onended=()=>{
   if(currentCall!==call)return
   currentCall=null
   bed.gain.setTargetAtTime(1,ctx.currentTime,.11)
  }
  call.start()
 }
 // Preload the next shuffled selection near the end. Keep the current
 // song audible during a manual seek until the new buffer is ready.
 let playing, pending
 function prepare(file) {
  if(pending?.file===file)return pending
  pending?.request.abort()
  const item=pending={file,request:new AbortController()}
  fetch("./pkg/viraj/"+file,{signal:item.request.signal}).then(response=>{
   if(!response.ok)throw Error("Music unavailable: "+response.status)
   return response.arrayBuffer()
  }).then(bytes=>ctx.decodeAudioData(bytes)).then(buffer=>{
   if(pending===item)item.buffer=buffer
  }).catch(error=>{
   if(pending===item){item.failed=true;console.warn("Radio",file,error)}
  })
  return item
 }
 function blend(param,t,duration,peak,incoming){
  param.cancelScheduledValues(t)
  for(let i=0;i<=32;i++) {
   const angle=Math.PI*i/64
   const value=peak*(incoming?Math.sin(angle):Math.cos(angle))
   if(i===0)param.setValueAtTime(value,t)
   else param.linearRampToValueAtTime(value,t+duration*i/32)
  }
 }
 function tune(file,trim,next,t){
  if(playing?.file!==file){
   const item=prepare(file)
   if(item.failed)return -1
   if(!item.buffer)return 0
   const old=playing
   let duration=.08
   if(old && !old.ended){
    const left=old.end-t
    duration=left<=5.1?Math.max(.08,left):.8
    blend(old.fade.gain,t,duration,old.fade.gain.value,false)
    old.source.stop(t+duration+.01)
   }
   pending=null
   const source=ctx.createBufferSource(),fade=ctx.createGain()
   source.buffer=item.buffer
   const deck=playing={file,source,fade,start:t,end:t+item.buffer.duration}
   blend(fade.gain,t,duration,trim,true)
   source.connect(fade).connect(music)
   source.onended=()=>{deck.ended=true;source.disconnect();fade.disconnect()}
   source.start(t)
  }
  const left=playing.end-t
  if(left<=25)prepare(next)
  if(playing.ended || left<=0 || (left<=5 && pending?.buffer))return 1
  return Math.min(.99999,(t-playing.start)/playing.source.buffer.duration)
 }
 document.addEventListener("visibilitychange",()=>{
  if(document.hidden)ctx.suspend().catch(console.warn)
  else ctx.resume().catch(console.warn)
 })
 master.gain.value=0;master.connect(bed)
 // The only oscillator is the start signal. Rust mixes the six engine
 // levels. All layers advance in sync, even while a layer is inaudible.
 const bell=ctx.createOscillator(),beep=ctx.createGain(),level=beep.gain
 level.value=0;bell.connect(beep);beep.connect(master);bell.start()
 const anchors=[1200,2400,4200,6600,3000,5400]
 let bank=-1,layers=[]
 function selectEngine(id,rpm,t){
  const bytes=readyFiles.get("engine"+id)
  if(!bytes)return
  const pcm=new Int16Array(bytes.buffer,bytes.byteOffset,bytes.byteLength/2)
  for(const layer of layers){
   layer.vol.setTargetAtTime(0,t,.006)
   layer.loop.stop(t+.04)
  }
  bank=id
  layers=anchors.map((anchor,i)=>{
   const buffer=ctx.createBuffer(1,57600,24000)
   const samples=buffer.getChannelData(0),start=i*57600
   for(let j=0;j<samples.length;j++)samples[j]=pcm[start+j]/32768
   const loop=ctx.createBufferSource(),amp=ctx.createGain()
   loop.buffer=buffer;loop.loop=true
   loop.playbackRate.value=rpm/anchor
   amp.gain.value=0;loop.connect(amp);amp.connect(master)
   loop.start(t+.008)
   return {loop,vol:amp.gain,anchor}
  })
 }
 const source=ctx.createBufferSource(),data=ctx.createBuffer(1,ctx.sampleRate,ctx.sampleRate)
 const samples=data.getChannelData(0)
 for(let i=0;i<samples.length;i++)samples[i]=Math.random()*2-1
 source.buffer=data;source.loop=true
 const filter=ctx.createBiquadFilter(),gravel=ctx.createGain()
 gravel.gain.value=0;filter.Q.value=-3;source.connect(filter);filter.connect(gravel);gravel.connect(master);source.start()
 const voices=ctx.createBiquadFilter(),stands=ctx.createGain()
 voices.type="bandpass";voices.frequency.value=570;voices.Q.value=2.2
 stands.gain.value=0;source.connect(voices);voices.connect(stands);stands.connect(master)
 let lastGain=-1
 engine=(params,gain,voice,file,trim,next)=>{
  const [rpm,noise,hit,cue,crowd,id]=params
  const t=ctx.currentTime
  if(voice!==voiceGain){
   voiceGain=voice
   intercom.gain.setTargetAtTime(voice,t,.005)
   if(currentCall)bed.gain.setTargetAtTime(1-.43*voice,t,.018)
  }
  if(gain!==lastGain){
   music.gain.setTargetAtTime(gain,t,.024)
   lastGain=gain
  }
  voices.frequency.setTargetAtTime(570+40*Math.sin(t*7.85),t,.08)
  stands.gain.setTargetAtTime(crowd*.108,t,.09)
  master.gain.setTargetAtTime(rpm ? .78 : 0,t,.015)
  if(rpm && id!==bank)selectEngine(id,rpm,t)
  for(let i=0;i<layers.length;i++){
   const {loop,vol,anchor}=layers[i]
   if(rpm)loop.playbackRate.setTargetAtTime(rpm/anchor,t,.055)
   vol.setTargetAtTime(params[6+i],t,.031)
  }
  if(cue)bell.frequency.value=cue
  level.setTargetAtTime(cue?.055:0,t,.005)
  filter.frequency.setTargetAtTime(hit>0?250:780,t,.032)
  gravel.gain.setTargetAtTime(noise*.145+hit*.53,t,.026)
  return tune(file,trim,next,t)
 }
}
// Audio starts with a user gesture. Earlier focus changes can still cancel a call.
window.virajSpeak=()=>{}
window.virajAudio=(...p)=>engine?.(...p) ?? -2
window.virajCar=()=>Number(new URLSearchParams(location.search).get("car"))||0
window.virajNight=()=>new URLSearchParams(location.search).get("night")==="1"
window.virajStage=()=>Number(new URLSearchParams(location.search).get("stage"))||1
window.virajTurns=()=>new URLSearchParams(location.search).get("preview")==="turns" || location.pathname.includes("/953/turns/")
window.virajZoom=on=>document.body.classList.toggle("turn-demo",on)
window.virajPreview953=()=>new URLSearchParams(location.search).get("preview")==="953"
window.virajReady=()=>{status.textContent="";game.focus()}
addEventListener("keydown",enable)
game.addEventListener("pointerdown",()=>{game.focus();enable()})
function fail(e){status.textContent="Aegean Rally · "+(e?.message||e||"Could not start WebGPU.")}
addEventListener("unhandledrejection",e=>fail(e.reason))
export async function start(run) {
 const response = await fetch("./pkg/viraj/manifest.json")
 if (!response.ok) throw Error("Missing rally assets ("+response.status+")")
 const assets = await response.json()
 raceFiles = assets.raceFiles
 const pack = await download(assets.garage, undefined, meter("garage", assets.garage.length))
 status.textContent = "AEGEAN RALLY · Preparing garage…"
 run(pack)
}
