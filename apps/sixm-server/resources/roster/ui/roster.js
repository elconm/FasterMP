'use strict';
const $=id=>document.getElementById(id);
// The header and footer parts, or a stand-in when the page has no such part:
// a server keeps a host's edited files one by one, so this script can come
// with an older page (1.1 had no #server or #close-key).
const part=id=>$(id)||{classList:{toggle(){}}};
const root=$('roster'),list=$('members'),search=$('search');
const MAX=1024;
const SVG='http://www.w3.org/2000/svg';
let pending=null, newest=0, model=null, closing=false;
// Rows are kept and changed in place: the list is sent again whenever the ping
// changes, and a button replaced under the pointer would miss its click.
const kept=new Map();
function make(tag,className,...children){
  const el=document.createElement(tag);el.className=className;el.append(...children);return el;
}
function microphone(){
  const svg=document.createElementNS(SVG,'svg');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
  for(const [d,name] of [['M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z'],['M6 11a6 6 0 0 0 12 0M12 17v4M9 21h6'],['M4 3l16 18','slash']]){
    const path=document.createElementNS(SVG,'path');path.setAttribute('d',d);if(name)path.setAttribute('class',name);svg.append(path);
  }
  return svg;
}
function build(id){
  const label=make('span','label'),level=make('span','level'),you=make('span','you','You'),session=make('span','session-id','#'+id),mic=make('button','mic',microphone());
  mic.type='button';
  mic.addEventListener('click',()=>mute(id));
  return {label,level,you,mic,item:make('li','',make('span','name',label,level,you),make('span','side',mic,session))};
}
function row(r){
  let k=kept.get(r.id);
  if(!k)kept.set(r.id,k=build(r.id));
  k.label.textContent=r.name;
  k.you.hidden=!r.self;
  // The server's level for them (its `online` game mode); none without it.
  k.level.hidden=!r.level;
  k.level.textContent=r.level?'Lv '+r.level:'';
  k.level.title=r.level?'Level '+r.level:'';
  if(r.self)k.item.setAttribute('aria-current','true');else k.item.removeAttribute('aria-current');
  // Only others: what this player says is turned on and off in Settings.
  k.mic.hidden=!model.voice||r.self;
  k.mic.setAttribute('aria-pressed',String(r.muted));
  k.mic.setAttribute('aria-label','Mute '+r.name);
  k.mic.title=r.muted?'Muted for you. Click to hear them again':'Mute for you';
  return k.item;
}
async function mute(id){
  const r=model?.rows.find(r=>r.id===id);
  if(!r||r.self||!model.voice)return;
  // The game answers with the list as it is now.
  try{await fetch('https://'+GetParentResourceName()+'/roster-mute',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id,muted:!r.muted})});}
  catch(_){}
}
function draw(){
  if(!model)return;
  const query=search.value.trim().toLowerCase().replace(/^#/, '');
  const found=model.rows.filter(r=>!query||r.name.toLowerCase().includes(query)||String(r.id).includes(query));
  const previous=list.scrollTop;
  part('total').textContent=model.rows.length;
  part('story-hint').hidden=!(model.mode==='story'&&model.rows.length===1&&model.rows[0].self);
  part('matches').textContent=query?found.length+' found':'';
  // The server's name as the server list shows it; FasterMP where it isn't known.
  part('server').textContent=model.server||'FasterMP';
  part('mode').textContent=model.mode==='story'?'Story Mode':model.mode==='free'?'Free Roam':'This session';
  // The key that opened the list closes it: the bound one, else the backtick.
  const key=typeof model.closeKey==='string'&&model.closeKey?model.closeKey:'`';
  const cap=part('close-key');cap.textContent=key;cap.classList.toggle('grave',key==='`');
  part('latency').textContent=Number.isInteger(model.latency)?'Server ping: '+model.latency+' ms':'Live session';
  part('empty').hidden=found.length>0;
  list.hidden=found.length===0;
  const here=new Set(model.rows.map(r=>r.id));
  for(const id of kept.keys())if(!here.has(id))kept.delete(id);
  const rows=found.map(row);
  if(rows.length!==list.children.length||rows.some((item,i)=>item!==list.children[i])){
    const active=document.activeElement, inside=list.contains(active)&&active!==list;
    list.replaceChildren(...rows);
    list.scrollTop=previous;
    // Moving a row takes the focus from its button.
    if(inside&&!list.hidden)(list.contains(active)?active:list).focus({preventScroll:true});
  }
}
function accept(data){
  switch(data?.type){
    case 'sixm-roster-close':
      pending=null;model=null;root.hidden=true;list.replaceChildren();kept.clear();window.SixMPad?.dismiss?.(false);return;
    case 'sixm-roster-start':
      if(!Number.isSafeInteger(data.id)||data.id<=newest||!Number.isInteger(data.total)||data.total<1||data.total>MAX)return;
      newest=data.id;pending={id:data.id,total:data.total,mode:data.mode,latency:data.latency,server:typeof data.server==='string'&&data.server.trim()?data.server.trim().slice(0,48):null,voice:data.voice===true,closeKey:data.closeKey,rows:[]};return;
    case 'sixm-roster-part':
      if(!pending||data.id!==pending.id||data.first!==pending.rows.length+1||!Array.isArray(data.rows)||pending.rows.length+data.rows.length>pending.total)return;
      for(const r of data.rows){
        if(!r||!Number.isSafeInteger(r.id)||r.id<1||typeof r.name!=='string'||r.name.length>80)return;
        pending.rows.push({id:r.id,name:r.name||'Player',self:r.self===true,muted:r.muted===true,level:Number.isSafeInteger(r.level)&&r.level>=1&&r.level<=9999?r.level:null});
      }
      return;
    case 'sixm-roster-commit':
      if(!pending||data.id!==pending.id||pending.rows.length!==pending.total)return;
      const first=root.hidden;
      model=pending;pending=null;
      if(first){search.value='';root.hidden=false;}
      draw();
      if(first){list.scrollTop=0;list.focus();}
  }
}
async function close(){
  if(root.hidden||closing)return;
  closing=true;
  try{const response=await fetch('https://'+GetParentResourceName()+'/roster-close',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'});await response.json();}
  catch(_){}
  finally{closing=false;}
}
window.addEventListener('message',({data})=>accept(data));
window.addEventListener('keydown',e=>{
  if(root.hidden||e.isComposing||e.repeat)return;
  // Backtick is the key under Esc on every layout, as the game binds it: known
  // by its place, as its character can be another or come too late to name it.
  const key=model?.closeKey;
  if((key==null||key==='`'?e.code==='Backquote':e.key.toUpperCase()===key)||e.key==='Escape'){e.preventDefault();close();}
});
search.addEventListener('input',()=>{list.scrollTop=0;draw();});
// A controller goes from one microphone to the next; without voice there are
// none, and it scrolls.
function step(by,active){
  const mics=[...list.querySelectorAll('.mic:not([hidden])')], at=mics.indexOf(active);
  if(!mics.length){list.focus();list.scrollBy(0,by*43);return;}
  const top=list.getBoundingClientRect().top;
  const next=at<0?mics.find(m=>m.getBoundingClientRect().top>=top)||mics[mics.length-1]:mics[Math.max(0,Math.min(at+by,mics.length-1))];
  next.focus({preventScroll:true});
  if(next===mics[0])list.scrollTop=0;else next.closest('li').scrollIntoView({block:'nearest'});
}
window.SixMPad?.bind(root,{
  back:close,
  preferred:()=>search,
  handle(action,active){
    if(action==='up'||action==='down'){if(!list.hidden)step(action==='up'?-1:1,active);return true;}
    if(action==='left'||action==='right'||action==='page_up'||action==='page_down'){if(!list.hidden){list.focus();list.scrollBy(0,(action==='left'||action==='page_up'?-1:1)*list.clientHeight*.9);}return true;}
    if(action==='secondary'){search.focus();window.SixMPad.openKeyboard(search);return true;}
    if(action==='accept'&&active===list){search.focus();window.SixMPad.openKeyboard(search);return true;}
    return false;
  }
});
