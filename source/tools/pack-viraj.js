// Stream only the selected race sheets. The shared build compiles both games.
const fs = require("node:fs"), path = require("node:path");
const root = path.join(__dirname, "..");
const out = path.join(root, "web/pkg/viraj");
const source = path.join(root, "examples/viraj");
fs.mkdirSync(out, {recursive:true});
const {compact,commonFiles,musicFiles}=require("../examples/viraj/compact-art.js");
const {createHash}=require("node:crypto");
const art=path.join(source,"art");
const u32=n=>{const b=Buffer.alloc(4); b.writeUInt32LE(n); return b;};
function versioned(file,data) {
  const hash=createHash("sha256").update(data).digest("hex").slice(0,12);
  return {url:"./pkg/viraj/"+file+"?v="+hash,length:data.length};
}
const files=commonFiles().map(name=>{
  const key=Buffer.from("art/"+name), data=fs.readFileSync(path.join(art,name));
  return Buffer.concat([u32(key.length),key,u32(data.length),data]);
});
const garage=Buffer.concat([u32(files.length),...files]);
fs.writeFileSync(path.join(out,"garage.pack"),garage);
fs.mkdirSync(path.join(out,"music"),{recursive:true});
for (const name of [...musicFiles(),"engine-credits.txt"]) {
  fs.copyFileSync(path.join(art,name),path.join(out,name));
}

const race=path.join(out,"race");
compact(race);
const bank=fs.readFileSync(path.join(art,"engines.wav"));
const stride=6*57600*2;
if(bank.length!==44+26*stride || bank.toString("ascii",36,40)!=="data")
  throw Error("Unexpected engine bank layout");
for(let id=0;id<26;id++){
  const start=44+id*stride;
  fs.writeFileSync(path.join(race,"engine"+id+".pcm"),bank.subarray(start,start+stride));
}
const manifest={};
for(const name of fs.readdirSync(race)){
  if(!/^(?:engine\d+\.pcm|(?:car|route)\d+\.vra)$/.test(name))continue;
  const data=fs.readFileSync(path.join(race,name));
  manifest[path.parse(name).name]=versioned("race/"+name,data);
}
const assets = {garage: versioned("garage.pack",garage), raceFiles: manifest};
fs.writeFileSync(path.join(out,"manifest.json"), JSON.stringify(assets));
