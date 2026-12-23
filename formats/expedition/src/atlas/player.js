const views=data.visits;
let visit, current=0, focus=null, playing=false, frameId=0, speed=1;
let logIndex, timer=0, controls=[];
const slider=byId("frame");
const stageNames={explore:"On the trail",encounter:"Guardian court",return:"Return journey",
  won:"Delivered",frozen:"Party frozen"};
const names={departure:"Set out",gear:"Forge gear",hearth:"Light the hearth",
  enter:"Enter the court",strike:"First strike",wound:"First wound",shift:"New attack cycle",
  down:"Traveler down",victory:"Guardian defeated",return:"Leave the court",
  delivery:"Deliver the seal",frozen:"Party frozen",budget:"Time limit reached"};
const sec=t=>Math.floor(t/60);
const pad=n=>String(n).padStart(2,"0");
const clock=t=>pad(Math.floor(sec(t)/60))+":"+pad(sec(t)%60);
const title=(id,value)=>{byId(id).textContent=value};
function node(tag,text,parent,cls) {
  const e=document.createElement(tag);
  if(cls)e.className=cls;
  e.textContent=text;parent.appendChild(e);
  return e;
}
function eventTitle(m) {
  const what=m.kind==="gather"?"Gather "+visit.map.sites[m.site].kind:names[m.kind];
  return m.seat==null ? what : what+" · P"+(m.seat+1);
}
function select(indices,i) {
  Array.from(indices.children).forEach((e,k)=>e.setAttribute("aria-current",String(k===i)));
}
function stop(){
  playing=false;
  clearTimeout(timer);
  cancelAnimationFrame(frameId);
  byId("symbol").setAttribute("d","M4 2 16 9 4 16Z");
  byId("play").setAttribute("aria-label","Play chapter");
}
function play(){
  if(playing){stop();return}
  if(current===visit.frames.length-1) show(0);
  let target=visit.frames[current].t;
  let previous=performance.now();
  playing=true;
  byId("symbol").setAttribute("d","M4 2H8V16H4ZM11 2H15V16H11Z");
  byId("play").setAttribute("aria-label","Pause");
  function tick(now) {
    target+=(now-previous)*.06*speed;
    previous=now;
    let next=current;
    while(visit.frames[next+1]?.t<=target)next++;
    if(current!==next) show(next);
    if(current===visit.frames.length-1) stop();
    // Skip empty refreshes on high-rate displays and never poll while idle.
    if(playing) {
      const untilNext=(visit.frames[current+1].t-target)/(.06*speed);
      timer=setTimeout(()=>{frameId=requestAnimationFrame(tick)},clamp(untilNext-8,33,120));
    }
  }
  frameId=requestAnimationFrame(tick);
}

function timeline() {
  byId("moments").replaceChildren();byId("notches").replaceChildren();
  for(const [pos,mark] of visit.marks.entries()){
    const t=visit.frames[mark.frame].t;
    const entry=node("button","",byId("moments"),"moment");
    entry.dataset.key=String(["wound","victory","delivery","frozen","down"].includes(mark.kind));
    node("i","",entry);node("time",clock(t),entry);
    node("strong",eventTitle(mark),entry);
    entry.title=(mark.site==null?"":pretty(visit.map.sites[mark.site].id)+" · ")+"Boundary "+t;
    entry.onclick=()=>{
      stop();show(mark.frame,pos);
      if(matchMedia("(max-width:950px)").matches && byId("view").getBoundingClientRect().top<0)
        byId("view").scrollIntoView({block:"start"});
    };
    const notch=node("i","",byId("notches"));
    notch.style.left=100*mark.frame/Math.max(1,visit.frames.length-1)+"%";
  }
}

function show(index,selected) {
  current=index;
  const frame=visit.frames[index];
  const i=selected ?? visit.marks.findLastIndex(m=>m.frame<=index);
  const mark=visit.marks[i];
  if(logIndex!==i) {
    const list=byId("moments");
    select(list,i);
    const el=list.children[i];
    const bounds=list.getBoundingClientRect();
    const box=el.getBoundingClientRect();
    if(box.top<bounds.top || box.bottom>bounds.bottom)
      list.scrollTop+=box.top-bounds.top-bounds.height*.4;
    logIndex=i;
  }
  title("stage",stageNames[frame.stage]);
  title("clock",clock(frame.t));
  title("counter","Boundary "+frame.t+" / "+visit.ticks);
  title("coordinate",focus===null?(frame.boss?"Court · XZ, metres":"Valley · XZ, metres"):
    "P"+(focus+1)+" · "+pair(frame.party[focus]).map(n=>n.toFixed(1)).join(", ")+" m");
  title("world","World tick "+String(BigInt(visit.world.first_tick)+BigInt(frame.t)));
  for(const key of ["timber","stone","berries"]) title(key,frame.camp[key]);
  const carried=["gear","fire","seal"].filter(k=>frame.camp[k]);
  if(frame.stage==="won") title("next","Delivery complete · seal deposited");
  else if(frame.stage==="frozen") title("next","Journey failed · no delivery");
  else if(current===visit.frames.length-1) title("next","Time limit reached · no delivery");
  else title("next",carried.length ? carried.map(k=>({gear:"Equipped",fire:"Hearth lit",seal:"Seal held"})[k]).join(" · "):"Gathering supplies");
  slider.value=index;
  slider.setAttribute("aria-valuetext",clock(frame.t)+", boundary "+frame.t);
  const locations=[];
  for(let k=0;k<4;k++){
    const member=frame.party[k];
    controls[k].button.setAttribute("aria-pressed",String(focus===k));
    controls[k].warm.textContent="Heat "+member[2];
    controls[k].hp.textContent="HP "+member[3];
    locations.push("Traveler "+(k+1)+" at "+pair(member).map(n=>n.toFixed(1)).join(", ")+" metres");
  }
  const desc=stageNames[frame.stage]+" at boundary "+frame.t+". "+locations.join(". ");
  byId("map").setAttribute("aria-label",visit.chapter.title);
  title("map-description",desc);
  paint(visit,index,focus,mark);
}

function choose(i) {
  stop();visit=views[i];logIndex=null;
  select(byId("tabs"),i);
  slider.max=visit.frames.length-1;
  title("duration"," / "+clock(visit.ticks));
  title("section","Chapter "+pad(i+1)+" of "+pad(views.length));
  title("name",visit.chapter.title);
  title("sampling","Samples every "+visit.step+" ticks + events · 60 Hz · "+visit.map.stride+" m elevation grid");
  timeline();
  byId("moments").scrollTop=0;
  const initial=Math.max(0,visit.marks.findIndex(m=>m.kind==="gear"));
  show(visit.marks[initial].frame,initial);
}

function evidence(){
  stop();
  const boundary=visit.frames[current].t;
  const command=".\\taktvale-bellback.exe __PRODUCT_SELECT__ "+data.file_blake3_256+
    "__SCENE_SELECT__ --route '"+visit.route+"' shot "+boundary+" "+visit.chapter.id+"-"+boundary+".png";
  title("capture","Capture "+visit.chapter.id+" at boundary "+boundary);
  title("shot",command);
  const list=byId("keys");
  list.replaceChildren();
  const rows=[
    ["Rehearsed route",data.route],["Campaign ID",data.outcome.campaign],
    ["__FILE_KIND__ BLAKE3-256",data.file_blake3_256],["Delivery history",data.outcome.head],
    ["Chapter",visit.chapter.id],["Regional anchor",visit.chapter.anchor.region.join(", ")],
    ["World interval",visit.world.first_tick+" – "+visit.world.world_tick],
    ["Final stage",visit.stage],["Final state",visit.state],["Input and event history",visit.trace]
  ];
  for(const [key,value] of rows) {node("dt",key,list);node("dd",value,list)}
  byId("evidence").showModal();
}

document.title=data.outcome.title+" · Taktvale field atlas";
title("title",data.outcome.title);
title("status",(data.outcome.complete?"Route complete":data.outcome.ok?"Route in progress":"Route interrupted")+
  " · "+data.outcome.deliveries.length+" of "+views.length+" delivered");
for(const [i,v] of views.entries()){
  const tab=node("button","",byId("tabs"));
  node("small",pad(i+1),tab);node("span",pretty(v.chapter.id),tab);
  tab.title=v.chapter.title;tab.onclick=()=>choose(i);
}
for(const [i,color] of colors.entries()){
  const button=node("button","",byId("party"),"traveler");
  button.style.setProperty("--col",color);
  const head=node("div","",button,"summary");
  node("b","",head);node("span","Traveler "+(i+1),head);
  const row=node("div","",button,"reading");
  controls.push({button,warm:node("span","",row),hp:node("span","",row)});
  button.onclick=()=>{focus=focus===i?null:i;show(current,logIndex)};
}
byId("all").onclick=()=>{focus=null;show(current,logIndex)};
byId("play").onclick=play;
byId("speed").onclick=()=>{
  speed=({1:2,2:4,4:.5,.5:1})[speed];title("speed",speed+"×");
};
slider.oninput=()=>{stop();show(Number(slider.value))};
byId("inspect").onclick=evidence;
document.addEventListener("visibilitychange",()=>{if(document.hidden)stop()});
choose(0);
new ResizeObserver(()=>paint(visit,current,focus,visit.marks[logIndex])).observe(byId("view"));
