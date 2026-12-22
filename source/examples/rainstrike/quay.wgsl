// Harbor ground and wet pavement reflections for the Susuki lighting pass.
fn floor_colour(p:vec2<f32>)->vec3<f32>{
  let w=world_at(p);
  let t=g.wind.w;
  let grid=clamp(round((w-vec2<f32>(500.))/vec2<f32>(600.,520.)),vec2<f32>(0.),vec2<f32>(2.,1.));
  let local=w-vec2<f32>(500.)-grid*vec2<f32>(600.,520.);
  let a=abs(local);
  let ix=i32(w.x);let iy=i32(w.y);
  let grit=hash2(vec2<i32>(w));
  let quay=a.x<=248.&&a.y<=196.;
  let across=a.y<=51.&&w.x>=500.&&w.x<=1700.;
  let down=a.x<=51.&&w.y>=500.&&w.y<=1020.;
  if(!quay&&!across&&!down){
    let ripple=vnoise(w*vec2<f32>(0.62,3.8)+vec2<f32>(t*9.,t*6.),11.);
    let wave=vnoise(w+vec2<f32>(t*5.,t*3.),52.);
    let n=0.65*ripple+0.35*wave;
    let reflection=0.5+0.5*cos(w.x*0.064+wave*1.5);
    let strip=smoothstep(0.48,0.72,n)*pow(reflection,4.);
    let tint=mix(vec3<f32>(253.,127.,77.),vec3<f32>(43.,183.,238.),0.5+0.5*sin(w.x*0.02));
    return vec3<f32>(4.,13.,25.)+vec3<f32>(16.,51.,65.)*n+strip*tint*0.7+select(0.,24.,n>0.71);
  }
  if(!quay){
    let d=select(a.x,a.y,across);
    var c=select(vec3<f32>(37.,51.,67.),vec3<f32>(107.,135.,146.),ix%6==0||iy%6==0);
    if(d>41.){c=select(vec3<f32>(30.,33.,36.),vec3<f32>(245.,163.,51.),(ix+iy)%18<8);}
    if(d>48.){c=vec3<f32>(117.,210.,218.);}
    return c+grit*11.;
  }
  let id=select(grid.x,5.-grid.x,grid.y>0.);
  let tile=vec2<i32>(w)/40;
  let u=ix%40;let v=iy%40;
  let noise=hash2(tile);
  var col=vec3<f32>(78.,97.,115.)*(0.78+0.23*noise);
  if(id==1.){col=vec3<f32>(110.,83.,79.)*(0.78+0.21*noise);}
  if(id==3.){col=vec3<f32>(73.,69.,105.)*(0.81+0.18*noise);}
  if(id==4.){col=vec3<f32>(57.,99.,91.)*(0.81+0.22*noise);}
  if(u==0||v==0){col*=0.46;}
  if(u==1||v==1){col+=vec3<f32>(12.);}
  if((u==4||u==36)&&(v==4||v==36)){col*=0.38;}
  if(abs(a.y-42.)<2.&&ix%36<21&&a.x>54.){col=vec3<f32>(232.,175.,76.);}
  if(abs(a.x-42.)<2.&&iy%36<21&&a.y>54.){col=vec3<f32>(235.,191.,106.);}
  let border=min(248.-a.x,196.-a.y);
  if(border<10.&&!across&&!down){
    col=select(vec3<f32>(30.,44.,59.),vec3<f32>(179.,119.,48.),(ix+iy)%26<9);
    if(border<3.){col=vec3<f32>(20.,32.,46.);}
  }
  if(id==5.){
    let r=length(local);
    if(abs(r-88.)<3.||abs(r-80.)<1.){col=vec3<f32>(230.,164.,65.);}
    if(a.x<23.&&a.y<25.&&(a.x>=16.||a.y<=4.)){col=vec3<f32>(173.,210.,203.);}
  }
  let wet=vnoise(w*vec2<f32>(0.7,1.8),37.);
  if(wet>0.59){col=col*0.7+vec3<f32>(22.,44.,62.)*smoothstep(0.47,0.68,vnoise(w*vec2<f32>(1.,5.)+t,8.));}
  return col+(grit-0.5)*12.;
}
fn shade(p:vec2<f32>,colour:vec3<f32>,info:vec2<u32>)->vec3<f32>{
  let uv=p/g.view.xy-0.5;
  var c=colour;
  if((info.g & OBJECT)==0u){
    let pos=world_at(p);
    let r=length(pos-g.ground2.xy);
    c+=vec3<f32>(21.,19.,8.)*max(0.,1.-r/40.);
  }
  return c*(1.07-0.44*dot(uv,uv));
}
