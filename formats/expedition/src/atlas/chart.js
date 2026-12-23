const byId = id => document.getElementById(id);
const data = JSON.parse(byId("journey").textContent);
const ink = "#153a34";
const cream = "#fff8df";
const colors = ["#c6472a", "#2366a1", "#087a59", "#8d417d"];
const clamp = (v,lo,hi) => Math.min(Math.max(v,lo),hi);
const pretty = str => str.replace(/[-_]/g," ").replace(/\b[a-z]/g,c=>c.toUpperCase());
const pair = p => [p[0]/data.metre, p[1]/data.metre];

function baseView(map, w, h) {
  const [min,max] = map.focus;
  const sx = max[0]-min[0], sz = max[1]-min[1];
  const zoom = Math.min((w-24)/(sx+23),(h-18)/(sz+22));
  const cx = (min[0]+max[0])/2, cz = (min[1]+max[1])/2;
  return {cx,cz,zoom,point:([x,z])=>[w/2+(x-cx)*zoom,h/2+(z-cz)*zoom]};
}

function hillshade(ctx, map, view, w, h) {
  // Use the recorded lattice samples. Leave unsurveyed margins as paper.
  const width = Math.min(1480,Math.ceil(w*1.2));
  const height = Math.ceil(h*width/w);
  const layer = document.createElement("canvas");
  layer.width = width; layer.height = height;
  const buffer = layer.getContext("2d");
  const raster = buffer.createImageData(width,height), pixels = raster.data;
  const {cm,cols,rows,low,stride} = map;
  const {cx,cz,zoom} = view;
  const size = w/width/zoom;
  const bands = [
    [-55,39,108,117],[-24,53,135,146],[-1,105,173,172],[0,230,201,147],
    [32,232,221,171],[115,198,206,146],[295,160,184,122],
    [540,109,150,107],[990,65,108,87],[1480,112,135,106],
    [2190,170,164,136],[3250,204,199,173],[3851,237,233,216]
  ];
  let noise=41245;
  for(let py=0;py<height;py++) {
    const z=(cz+(py+.5-height/2)*size-low[1])/stride;
    for(let px=0;px<width;px++) {
      const x=(cx+(px+.5-width/2)*size-low[0])/stride;
      const p=(py*width+px)*4;
      if(x<0 || x>=cols-1 || z<0 || z>=rows-1) continue;
      const ix=Math.floor(x), iz=Math.floor(z), k=iz*cols+ix;
      const a=x-ix, b=z-iz;
      const dx=cm[k+1]-cm[k],dz=cm[k+cols]-cm[k];
      const cross=cm[k]+cm[k+cols+1]-cm[k+1]-cm[k+cols];
      const v=cm[k]+dx*a+dz*b+cross*a*b;
      const gx=(dx+b*cross)/stride, gz=(dz+a*cross)/stride;
      let j=1;
      while(j<bands.length-1 && v>bands[j][0]) j++;
      const start=bands[j-1], end=bands[j];
      const f=clamp((v-start[0])/(end[0]-start[0]),0,1);
      noise=(Math.imul(noise,1664525)+1013904223)>>>0;
      let light=((noise>>>24)-128)/19;
      if(v>0) {
        light+=clamp((gx+gz)*.38,-36,28);
        const spacing = v>250 ? 100 : 50;
        const contour=Math.abs(v/spacing-Math.round(v/spacing))*spacing;
        const gradient=Math.min(20,Math.hypot(gx,gz)*size);
        if(gradient>.02) light-=Math.max(0,1-contour/gradient)*21;
      } else {
        light+=Math.sin(.55*py+2*Math.sin(.045*px))*2.6;
      }
      for(let c=0;c<3;c++) pixels[p+c]=start[c+1]*(1-f)+end[c+1]*f+light;
      pixels[p+3]=255;
    }
  }
  buffer.putImageData(raster,0,0);
  ctx.fillStyle="#e7e0c9"; ctx.fillRect(0,0,w,h);
  ctx.drawImage(layer,0,0,w,h);
}

function disk(ctx,x,y,r,color,edge,border=1) {
  ctx.beginPath();ctx.arc(x,y,r,0,2*Math.PI);
  if(color){ctx.fillStyle=color;ctx.fill()}
  if(edge){ctx.lineWidth=border;ctx.strokeStyle=edge;ctx.stroke()}
}

function prop(ctx, kind, x, y, scale) {
  ctx.save();
  ctx.translate(x,y);ctx.scale(scale,scale);
  ctx.fillStyle="#162e2533";
  ctx.beginPath();ctx.ellipse(2,1,6,2.5,0,0,2*Math.PI);ctx.fill();
  if(kind==="pine" || kind==="maple") {
    ctx.fillStyle="#624e34";ctx.fillRect(-1,-7,2,8);
    if(kind==="pine"){
      for(const i of [0,-4,-8]) {
        const w=6+i/4;
        ctx.fillStyle="#244f3a";
        ctx.beginPath();ctx.moveTo(-w,i-2);ctx.lineTo(0,i-11);ctx.lineTo(w,i-2);ctx.fill();
        ctx.fillStyle="#497457";
        ctx.beginPath();ctx.moveTo(-w,i-2);ctx.lineTo(0,i-11);ctx.lineTo(0,i-2);ctx.fill();
      }
    } else {
      disk(ctx,-3,-7,4,"#a25e2f");disk(ctx,2,-8,5,"#b97138");disk(ctx,-1,-12,4,"#dc9c47");
    }
  } else if(kind==="boulder"){
    disk(ctx,0,-3,4.8,"#818776",ink,.7);disk(ctx,-1,-4.5,3.5,"#b7bba6");
  } else {
    ctx.fillStyle="#725632";ctx.fillRect(-.8,-9,1.6,10);
    disk(ctx,0,-9,2.2,"#ffd872","#805b23");
  }
  ctx.restore();
}

function court(ctx,w,h) {
  const zoom=Math.min(w,h)/41;
  const point=([x,z])=>[w/2+x*zoom,h/2+z*zoom];
  const g=ctx.createRadialGradient(w*.45,h*.42,10,w/2,h/2,w*.7);
  g.addColorStop(0,"#92a574");g.addColorStop(1,"#4e735f");
  ctx.fillStyle=g;ctx.fillRect(0,0,w,h);
  ctx.save();ctx.translate(w/2,h/2);
  disk(ctx,0,0,16.7*zoom,"#67593c","#644427",2);
  disk(ctx,0,0,16.3*zoom,"#e3c48c","#ffebaf",2);
  disk(ctx,0,0,15*zoom,"#e9d6ac","#7e6132",1.5);
  for(let i=0;i<16;i++) {
    ctx.rotate(Math.PI/8);ctx.strokeStyle="#816b4350";ctx.lineWidth=1;
    ctx.beginPath();ctx.moveTo(0,2.5*zoom);ctx.lineTo(0,15*zoom);ctx.stroke();
    ctx.fillStyle=i%2?"#976336":"#aa4d29";
    ctx.beginPath();ctx.moveTo(0,15.9*zoom);ctx.lineTo(-4,15.45*zoom);
    ctx.lineTo(0,14.9*zoom);ctx.lineTo(4,15.45*zoom);ctx.fill();
  }
  for(const r of [2.5,6,10,13.2])disk(ctx,0,0,r*zoom,null,"#98734594");
  ctx.restore();
  return {zoom,point};
}

function ground(visit,arena,w,h) {
  const canvas=document.createElement("canvas");
  const ratio=Math.min(2,devicePixelRatio||1);
  canvas.width=Math.round(w*ratio);canvas.height=Math.round(h*ratio);
  const ctx=canvas.getContext("2d");
  ctx.scale(ratio,ratio);
  const map=visit.map;
  let view;
  if(arena) view=court(ctx,w,h);
  else {
    view=baseView(map,w,h);
    hillshade(ctx,map,view,w,h);
    for(const item of map.props)
      prop(ctx,item.kind,...view.point(item.at),clamp(view.zoom/6,.68,1.5));
  }
  return {w,h,ratio,canvas,view,visit,arena};
}

function trail(ctx, board, seat, until, tone, dashed) {
  const {arena,view,visit}=board;
  let drawing=false;
  ctx.beginPath();
  for(let i=0;i<=until;i++){
    const f=visit.frames[i];
    if(Boolean(f.boss)!==arena){drawing=false;continue}
    const [x,z]=view.point(pair(f.party[seat]));
    if(drawing) ctx.lineTo(x,z);
    else ctx.moveTo(x,z);
    drawing=true;
  }
  ctx.lineJoin="round";ctx.lineCap="round";
  ctx.setLineDash(dashed?[3.5,5]:[]);
  ctx.strokeStyle=dashed?"#fcf2cfbd":"#fff8dfd9";ctx.lineWidth=dashed?4:5;ctx.stroke();
  ctx.strokeStyle=tone;ctx.lineWidth=dashed?1.9:2.8;ctx.stroke();
  ctx.setLineDash([]);
}

function pins(board,frame,focus) {
  const {w,h,view}=board;
  const placed=[];
  const guardian=frame.boss?view.point(pair(frame.boss.at)):null;
  // The dot stays on the track. Move only an overlapping number, with a short leader.
  for(const [seat,p] of frame.party.entries()) {
    const r=focus===seat?13:w<570?8:11;
    const at=view.point(pair(p));
    let [x,y]=at;
    const clear=()=>x>r && x<w-r && y>r && y<h-r &&
      placed.every(q=>Math.hypot(x-q.x,y-q.y)>=r+q.r+3) &&
      (!guardian || Math.hypot(x-guardian[0],y-guardian[1])>r+18);
    if(!clear()) {
      search:for(let d=6;d<=66;d+=4) {
        for(let a=0;a<16;a++) {
          const t=a*Math.PI/8+seat*Math.PI/2;
          x=at[0]+d*Math.sin(t);
          y=at[1]-d*Math.cos(t);
          if(clear()) break search;
        }
      }
    }
    placed.push({x,y,r,at});
  }
  return placed;
}

function labels(ctx, board, pins, site) {
  const {view,w,h,visit}=board;
  const small=w<570;
  const crowded=view.zoom<2;
  const points=visit.map.sites.map((s,i)=>({s,i,at:view.point(s.at)}));
  const wanted=new Set(["forge","hearth","den","beacon"]);
  const used=[[0,0,150,60],[w-60,0,w,76],[0,h-48,110,h]];
  for(const {x,y,r} of pins)
    used.push([x-r-2,y-r-2,x+r+2,y+r+2]);
  for(const {s,i,at:[x,z]} of points){
    const r=i===site ? 8 : wanted.has(s.kind) ? 5.5 : 3.5;
    disk(ctx,x,z,r,i===site?"#bd4e2d":ink,cream,1.6);
    if(wanted.has(s.kind))disk(ctx,x,z,1.5,cream);
    used.push([x-r-1,z-r-1,x+r+1,z+r+1]);
  }
  const rank=p=>p.i===site ? 0 : wanted.has(p.s.kind)?1:2;
  ctx.font="600 "+(small?10:12)+"px Segoe UI, sans-serif";
  ctx.textAlign="center"; ctx.textBaseline="middle";
  for(const p of points.sort((a,b)=>rank(a)-rank(b))) {
    if((small||crowded)&&rank(p)>1) continue;
    const [x,y]=p.at, name=pretty(p.s.id), width=ctx.measureText(name).width+16;
    const half=width/2;
    const spots=[[0,-31],[0,31],[half+17,0],[-half-17,0],[half-3,-46],[-half+3,46],
      [-half-4,-31],[half+4,31],[0,63],[0,-63]];
    for (const [dx,dy] of spots){
      const x0=x+dx, y0=y+dy;
      const box=[x0-half-3,y0-13,x0+half+3,y0+13];
      if(box[0]<5 || box[1]<5 || box[2]>w-5 || box[3]>h-5 ||
         used.some(([a,b,c,d])=>box[0]<c&&box[2]>a&&box[1]<d&&box[3]>b)) continue;
      used.push(box);
      ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(x0,y0);
      ctx.strokeStyle="#203a32b0";ctx.lineWidth=1;ctx.stroke();
      ctx.beginPath();ctx.roundRect(x0-half,y0-10,width,20,4);
      ctx.fillStyle=p.i===site?"#913a21":wanted.has(p.s.kind)?"#143931f5":"#fff6dbed";
      ctx.fill();
      ctx.fillStyle=rank(p)<2?cream:ink;ctx.fillText(name,x0,y0);
      break;
    }
  }
}

let background;
function paint(visit,current,focus,event) {
  const canvas=byId("map");
  const w=canvas.clientWidth, h=canvas.clientHeight;
  if(!w||!h)return;
  const frame=visit.frames[current], arena=Boolean(frame.boss);
  if(!background || background.w!==w || background.h!==h ||
     background.visit!==visit || background.arena!==arena ||
     background.ratio!==Math.min(2,devicePixelRatio||1)){
    background=ground(visit,arena,w,h);
    canvas.width=background.canvas.width;canvas.height=background.canvas.height;
  }
  const ctx=canvas.getContext("2d");
  const {view,ratio}=background;
  ctx.setTransform(1,0,0,1,0,0);ctx.drawImage(background.canvas,0,0);ctx.scale(ratio,ratio);
  const order=[0,1,2,3].sort((i,j)=>Number(i===focus)-Number(j===focus));
  for(const i of order){
    ctx.globalAlpha=focus===null || i===focus ? 1 : .2;
    trail(ctx,background,i,visit.frames.length-1,colors[i],true);
    trail(ctx,background,i,current,colors[i],false);
  }
  ctx.globalAlpha=1;
  const numbered=pins(background,frame,focus);
  if(arena) {
    const [x,z]=view.point(pair(frame.boss.at));
    disk(ctx,x,z,17,ink,cream,2);
    ctx.beginPath();ctx.moveTo(x-9,z-6);ctx.lineTo(x-4,z);
    ctx.lineTo(x,z-7);ctx.lineTo(x+4,z);ctx.lineTo(x+9,z-6);
    ctx.lineTo(x+6,z+5);ctx.lineTo(x-6,z+5);
    ctx.fillStyle="#f0bd72";ctx.fill();
  } else labels(ctx,background,numbered,event?.site);
  for(const i of order) {
    const {x,y,at}=numbered[i];
    if(x!==at[0] || y!==at[1]) {
      ctx.beginPath();ctx.moveTo(...at);ctx.lineTo(x,y);
      ctx.lineWidth=3.4;ctx.strokeStyle=cream;ctx.stroke();
      ctx.lineWidth=1.5;ctx.strokeStyle=colors[i];ctx.stroke();
      disk(ctx,...at,2.5,colors[i],cream);
    }
  }
  for(const i of order){
    const {x,y:z,r:radius}=numbered[i];
    ctx.globalAlpha=focus===null || i===focus ? 1 : .54;
    disk(ctx,x,z+1,radius+1.3,"#132e2894");
    disk(ctx,x,z,radius,colors[i],cream,1.8);
    ctx.textAlign="center";ctx.textBaseline="middle";
    ctx.font="bold "+(radius+1)+"px Segoe UI, sans-serif";ctx.fillStyle="white";
    ctx.fillText(String(i+1),x,z+.4);
  }
  ctx.globalAlpha=1;
  const length=10**Math.floor(Math.log10(88/view.zoom));
  byId("scale").querySelector("span").textContent=length+" m";
  byId("scale").querySelector("i").style.width=length*view.zoom+"px";
  byId("boss").hidden=!arena;
  if(arena) {
    byId("boss-title").textContent="Guardian · "+frame.boss.hp+" HP · Phase "+frame.boss.phase;
    byId("boss").querySelector("i").style.width=100*frame.boss.hp/visit.guardian_hp+"%";
  }
}
