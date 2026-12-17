'use strict';
const $=id=>document.getElementById(id), frame=$('chat'), log=$('history'), form=$('compose'), line=$('line');
const tones={dim:'#a1a1aa',warn:'#fbbf24',text:'#fafafa',accent:'#93c5fd',good:'#86efac',value:'#e4e4e7'};
let state=null,recall=null,draft='',pending=false,epoch=0;
const toBottom=()=>{log.scrollTop=log.scrollHeight;};
let lastEdit=null;
// Tab: what was typed before the first Tab, and how many since. The chat's
// script completes (commands, players, /help's), so the page only asks.
let tabBase=null,tabStep=0,tabRequest=0;
function resetTab(){tabBase=null;tabStep=0;tabRequest++;}
async function complete(){
  if(!state?.open||pending||composing)return;
  if(tabBase===null){tabBase=line.value;tabStep=0;}else tabStep++;
  const base=tabBase,step=tabStep,request=++tabRequest,session=state.session;
  try{
    const r=await fetch('/server-chat',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:'complete',text:base,step,session})});
    const p=await r.json();
    if(!p?.ok||typeof p.text!=='string'||!state?.open||state.session!==session||request!==tabRequest)return;
    line.value=p.text;line.setSelectionRange(line.value.length,line.value.length);checkLength();
    const out=$('suggestions');out.replaceChildren();
    const matches=Array.isArray(p.matches)?p.matches:[],first=matches.length?step%matches.length:0;
    for(const m of matches.slice(first,first+4)){
      if(typeof m!=='string')continue;
      const li=document.createElement('li');li.textContent=m;out.append(li);
    }
  }catch(_){}
}
let composing=false, lastCompositionEnd=-Infinity;
line.addEventListener('compositionstart',()=>{composing=true;resetTab();});
// HTML maxlength counts UTF-16 units, but the chat resource counts code points.
const limit=Number(line.dataset.codepoints);
function checkLength(){
  let count=0;
  for(const ch of line.value){
    if(++count>limit){
      $('chat-status').textContent='Shorten your message to '+limit+' characters.';
      return false;
    }
  }
  $('chat-status').textContent='';
  return true;
}
line.addEventListener('compositionend',()=>{
  composing=false;lastCompositionEnd=performance.now();checkLength();suggestions();
});
function sendOnEnter(){
  if(state?.open&&!composing&&performance.now()-lastCompositionEnd>=160&&!document.querySelector('[role=dialog]')){
    void action('send');
  }
}
function suggestions(){
  const word=/^\/([^\s]*)$/.exec(line.value);const out=$('suggestions');out.replaceChildren();
  if(!word)return;
  const q=word[1].toLowerCase();
  for(const s of (state?.commands||[]).filter(x=>typeof x?.name==='string'&&x.name.toLowerCase().startsWith(q)).slice(0,4)){
    const li=document.createElement('li');li.textContent='/'+s.name+(s.help?'  '+s.help:'');out.append(li);
  }
}
function present(next){
  const wasOpen=state?.open===true, wasAtBottom=log.scrollHeight-log.clientHeight-log.scrollTop<18, oldScroll=log.scrollTop;
  const stateBeforeSession=state?.session;
  state=next;form.hidden=!next.open;frame.hidden=!next.open&&!next.lines.length;
  const reopened=next.open&&(!wasOpen||stateBeforeSession!==next.session);
  if(wasOpen!==next.open||reopened){if(!next.open)window.SixMPad?.dismiss(false,false);epoch++;pending=false;resetTab();$('chat-status').textContent='';}
  log.replaceChildren();
  for(const msg of next.lines){if(!Array.isArray(msg))continue;
    const row=document.createElement('div');
    for(const p of msg){if(typeof p?.text!=='string')continue;const span=document.createElement('span');span.textContent=p.text;
      if(typeof p.color==='string'&&Object.hasOwn(tones,p.color))span.style.color=tones[p.color];
      else if(Array.isArray(p.color)&&p.color.length===3&&p.color.every(x=>Number.isFinite(x)))span.style.color='rgb('+p.color.map(x=>Math.round(Math.min(255,Math.max(0,x)))).join(',')+')';
      // An admin's tag may be bold.
      if(p.bold===true)span.style.fontWeight='700';
      row.append(span);
    }
    log.append(row);
  }
  if(reopened){
    // A pause hides the page but keeps its input. A new edit starts empty.
    if(next.edit==null||next.edit!==lastEdit){
      line.value=typeof next.initial==='string'?next.initial:'';recall=null;draft='';
      line.setSelectionRange(line.value.length,line.value.length);
    }
    lastEdit=next.edit;line.focus();
    if(!composing)checkLength();
  }
  if(!wasOpen||wasAtBottom)toBottom();else log.scrollTop=oldScroll;
  if(tabBase===null)suggestions();
}
async function action(kind){
  if(!state?.open||(pending&&kind==='send'))return;
  if(kind==='send'&&(composing||!checkLength()))return;
  resetTab();suggestions();
  const own=++epoch;pending=true;
  try{
    const r=await fetch('/server-chat',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:kind,text:kind==='send'?line.value:'',session:state.session})});
    const payload=await r.json();
    if(own===epoch&&payload?.error)$('chat-status').textContent=payload.error;
  }catch(_){if(own===epoch)$('chat-status').textContent='Chat could not reach FasterMP.';}
  finally{if(own===epoch)pending=false;}
}
window.addEventListener('message',({data:d})=>{

  if(d?.type!=='sixm-server-chat')return;
  const list=x=>Array.isArray(x)?x:[];
  present({...d,lines:list(d.lines),commands:list(d.commands),history:list(d.history)});
});
line.oninput=e=>{recall=null;resetTab();if(!composing&&!e.isComposing){checkLength();suggestions();}};
form.onsubmit=e=>{e.preventDefault();void action('send');};
$('send').onclick=()=>void action('send');
$('close').onclick=()=>void action('close');
window.addEventListener('keydown',e=>{
  if(!state?.open||e.isComposing||e.keyCode===229)return;
  // Do not rely on WebView's implicit form submission. Consume repeats too
  // so one held Enter cannot fall through to a second submit.
  if(e.key==='Enter'&&e.target===line){
    e.preventDefault();
    if(!e.repeat)sendOnEnter();
    return;
  }
  if(e.key==='Tab'&&e.target===line&&!e.shiftKey){e.preventDefault();void complete();return;}
  if(e.repeat)return;
  if(e.key==='Escape'){e.preventDefault();void action('close');return;}
  // The spawn menu's key, when it is one that types nothing (F3): FasterMP
  // opens the menu, the box keeps what was typed.
  if(/^F\d{1,2}$/.test(state.spawnKey||'')&&e.key.toUpperCase()===state.spawnKey){e.preventDefault();void action('spawn');return;}
  if(e.key==='PageUp'||e.key==='PageDown'){e.preventDefault();log.scrollTop+=(e.key==='PageUp'?-1:1)*log.clientHeight*.8;return;}
  const sent=state.history||[];
  if(!sent.length||!['ArrowUp','ArrowDown'].includes(e.key))return;
  e.preventDefault();
  if(e.key==='ArrowUp'){if(recall===null){draft=line.value;recall=sent.length-1;}else recall=Math.max(0,recall-1);}
  else if(recall!==null){recall++;if(recall>=sent.length)recall=null;}else return;
  resetTab();line.value=recall===null?draft:sent[recall];checkLength();line.setSelectionRange(line.value.length,line.value.length);suggestions();
});


window.SixMPad?.bind(form,{
  preferred:()=>line,
  back:()=>void action('close'),
  handle(control,active,device){
    if(control==='accept'){if(device==='keyboard')sendOnEnter();else window.SixMPad.openKeyboard(line);return true;}
    if(control==='secondary'){void action('send');return true;}
    if(control==='tertiary'){log.scrollTop-=log.clientHeight*.8;return true;}
    if(control==='page_up'||control==='page_down'){
      log.scrollTop+=(control==='page_up'?-1:1)*log.clientHeight*.8;return true;
    }
    if(control==='up'||control==='down'){
      line.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:control==='up'?'ArrowUp':'ArrowDown'}));
      return true;
    }
    return false;
  },
});
