'use strict';
const $ = id => document.getElementById(id);
const shell=SixMMenu.createShell($('app'));
const TABS=['servers','favourites','history','direct'];
// Every tab along the header, in order, for LB and RB.
const HEADER=[...TABS,'settings','guide'];
const ui = { building: null, model: null, selected: null, filter: 'all', tab: 'servers', after: null, topic: 'start', picture: '', header: null, pending: false, visible: [], setupKey: null, nameError: '', filesCode: null };
const modeName = mode => mode === 'story' ? 'Story Mode' : mode === 'free' ? 'Online' : 'Multiplayer';
const txt = (id,v) => { $(id).textContent = v || ''; };
const hide = (id,v) => { $(id).hidden = v; };
const el = (tag,cls,text) => { const e=document.createElement(tag); if(cls)e.className=cls; if(text!=null)e.textContent=text; return e; };
const STAR='M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z';
function icon(path,cls){
  const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),p=document.createElementNS(ns,'path');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');if(cls)svg.setAttribute('class',cls);
  p.setAttribute('d',path);svg.append(p);return svg;
}
// A flat tile in a colour picked from the name, with its initials. A server with an icon
// (sixm-icon, by server id) shows it over them; without one, or if it won't draw, the initials.
// Dark tiles with a lighter letter of the same hue, beside the list site's lime.
const TILE=[['#24331a','#c0fa54'],['#183033','#7fe0d2'],['#35281a','#f5c451'],['#2a2240','#b9a7ff'],['#3a1f27','#ff9bb0'],['#1a2a3d','#8fc3ff'],['#2f2f1c','#e3e07a'],['#23272d','#d6d9de']];
const ICONS=new Map();
function tile(name,cls,id){
  let h=0;for(const c of name||'')h=(h*31+c.charCodeAt(0))>>>0;
  const words=(name||'?').replace(/[^\p{L}\p{N} ]/gu,' ').split(/\s+/).filter(Boolean);
  const t=el('span','tile '+(cls||''),(words.length>1?words[0][0]+words[1][0]:(words[0]||'?').slice(0,2)).toUpperCase());
  [t.style.background,t.style.color]=TILE[h%TILE.length];t.setAttribute('aria-hidden','true');
  if(id){t.dataset.icon=id;showIcon(t);}
  return t;
}
// Icons of servers the list no longer shows are dropped: the game forgets them too.
function keepIcons(servers){
  const live=new Set(servers.map(s=>s?.id));
  for(const id of ICONS.keys())if(!live.has(id))ICONS.delete(id);
}
function showIcon(t){
  t.querySelector('img')?.remove();
  const src=ICONS.get(t.dataset.icon);if(!src)return;
  const img=document.createElement('img');img.alt='';img.decoding='async';
  // A picture that won't draw leaves the initials.
  img.onerror=()=>img.remove();img.src=src;t.append(img);
}
function ping(ms){
  if(typeof ms!=='number')return {text:'—',cls:'none'};
  return {text:ms+' ms',cls:ms<60?'good':ms<120?'fair':'poor'};
}
function ago(at){
  if(!at)return '';
  const s=Math.max(0,Date.now()/1000-at);
  if(s<90)return 'just now';
  if(s<3600)return Math.round(s/60)+' minutes ago';
  if(s<5400)return 'an hour ago';
  if(s<86400)return Math.round(s/3600)+' hours ago';
  const d=Math.round(s/86400);
  if(d===1)return 'yesterday';
  if(d<30)return d+' days ago';
  return 'on '+new Date(at*1000).toLocaleDateString('en-GB',{day:'numeric',month:'short'});
}
function validCharacterName(raw) {
  const value=raw.trim();
  return /^[A-Za-z0-9][A-Za-z0-9 _-]{1,14}[A-Za-z0-9]$/.test(value) && !value.includes('  ') && !/^(player|unnamed)$/i.test(value);
}
function nameFeedback() {
  if(!ui.model?.setup)return;
  txt('nameFeedback',ui.nameError || ui.model.setup.note || '');
  $('character').setAttribute('aria-invalid',String(!!(ui.nameError || /taken|required|valid/i.test(ui.model.setup.note || ''))));
}
const actions=SixMMenu.createActions({
  onBusy(value){ui.pending=value;buttons();},
  onError(route,message){
    if(route==='name' && ui.model?.setup){ui.nameError=message;nameFeedback();}
    else if(route==='direct')txt('directError',message);
    else txt('status',message);
  },
});
const action=(route,data)=>actions.run(route,data,{interrupt:route==="close"||route==="back"});
function guide(open) {
  if(!ui.model)return;
  if(open){shell.push('guide');topic(ui.topic||'start');}
  else shell.back();
  render();
  // The page scrolls, not the guide: start each screen at its top.
  $('app').scrollTop=0;
  if(open)document.querySelector('[data-topic][aria-pressed=true]')?.focus({preventScroll:true});
}
const TOPICS=[...document.querySelectorAll('[data-topic]')].map(b=>b.dataset.topic);
function topic(name){
  if(!TOPICS.includes(name))return;
  ui.topic=name;
  document.querySelectorAll('[data-topic]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.topic===name)));
  document.querySelectorAll('[data-page]').forEach(p=>{p.hidden=p.dataset.page!==name;});
}
// The header's name and Fluxer state, from the browser's model or Settings'.
function header(d){
  const name=d?.player||'';
  txt('playerName',name||'No name yet');txt('accountInitial',(name.trim()[0]||'?').toUpperCase());
  if(d)ui.header=d;
  const f=d?.fluxer;
  txt('fluxerState',f?.account?(f.account===name?'Signed in with Fluxer':'Fluxer: '+f.account):f?.waiting||f?.finishing?'Signing in to Fluxer…':'Sign in with Fluxer');
  $('account').classList.toggle('signed',!!f?.account);
  $('account').title=f?.account?'Your name and Fluxer account, in Settings':f?.waiting||f?.finishing?'Finish signing in in your web browser':'Sign in with Fluxer: your Fluxer name becomes your player name';
  // The Fluxer profile picture, once the game has it (a data: URL; the page loads no other images).
  const pic=f?.account&&/^data:image\/webp;base64,[A-Za-z0-9+/=]+$/.test(ui.picture)?ui.picture:'';
  if($('accountPicture').getAttribute('src')!==pic){if(pic)$('accountPicture').src=pic;else $('accountPicture').removeAttribute('src');}
  hide('accountPicture',!pic);hide('accountInitial',!!pic);
}
// Our community on Fluxer, from the header or the Guide: opens in the web browser.
async function community(){
  if(inSettings())return window.SixMRebinds?.fluxer('fluxer-community');
  const reply=await action('fluxer-community');
  if(reply?.note)txt('status',reply.note);
}
function back() {
  if(shell.current()==='guide'){guide(false);return;}
  if(ui.model?.files){void action('close');return;}
  void action(ui.model?.setup?'back':'close');
}
// Servers and the history in one shape: `key` is a listed server's id, or `h<n>` for a visit
// to a server that is no longer listed (an address typed in, mostly).
const history = () => ui.model?.history || [];
const listed = id => ui.model?.servers.find(s=>s.id===id);
function visitItem(v){
  const s=v.id&&listed(v.id);
  return s?{...serverItem(s),visit:v}:{key:'h'+v.index,name:v.name,description:v.direct?'Joined by address':'No longer listed',tags:[],visit:v};
}
function serverItem(s){
  return {key:s.id,server:s,name:s.name,description:s.description,tags:s.tags,visit:history().find(v=>v.id===s.id)};
}
function find(key){
  if(!key)return null;
  const s=listed(key);if(s)return serverItem(s);
  const v=history().find(v=>'h'+v.index===key);return v?visitItem(v):null;
}
function active() { return find(ui.selected); }
function buttons() {
  const it = active(), s = it?.server, m = ui.model;
  // The server the game is in can always be left.
  $('join').disabled = ui.pending || !it || (s ? !s.connected && (!s.compatible || m.joining) : m.joining);
  $('switchMode').disabled = ui.pending;
  $('favourite').disabled = ui.pending || !s;
  $('refresh').disabled = ui.pending || !m || m.reading;
  $('directJoin').disabled = ui.pending || !!m?.joining;
  $('saveName').disabled = ui.pending || !!m?.joining;
  for(const id of ['filesDownload','filesWithout','filesLeave'])$(id).disabled=ui.pending;
  if(m?.setup)welcomeFluxer(m.fluxer||{});
  $('character').readOnly = !!m?.joining;
}
function kicker(it){
  const s=it?.server, first=history()[0];
  if(s?.connected)return ui.model.joining?'Joining':'You are here';
  if(it?.visit&&first&&it.visit.index===first.index)return 'Continue · '+ago(first.at);
  if(it?.visit)return 'Played '+ago(it.visit.at);
  return s?modeName(s.mode)+(s.compatible?'':' · Needs another FasterMP version'):'';
}
function renderSelection() {
  const m=ui.model; if(!m)return;
  for(const row of [...$('list').children,...$('recent').children,...$('popular').children]){
    const selected=(row.dataset.server||row.dataset.pick)===ui.selected;
    row.classList.toggle('selected',selected);
    row.setAttribute('aria-pressed',String(selected));
  }
  const it=active(), s=it?.server;
  txt('serverKicker',kicker(it));
  txt('serverName',it?.name||'Select a server');
  $('serverName').classList.toggle('long',(it?.name||'').length>22);
  txt('serverDescription',it?.description||'');
  const tags=$('tags');tags.replaceChildren();
  if(s)tags.append(el('span','',modeName(s.mode)));
  for(const tag of it?.tags||[])tags.append(el('span','',tag));
  txt('population',s ? s.players+' / '+s.capacity+' players' : '');
  const p=s?ping(s.ping):null;
  txt('serverPing',p?.text);$('serverPing').className='ping '+(p?.cls||'');
  const fav=!!s?.favourite;
  $('favourite').setAttribute('aria-pressed',String(fav));
  $('favourite').setAttribute('aria-label',fav?'Remove from favourites':'Add to favourites');
  const switchNeeded = !!(s && m.switches?.[s.mode]);
  const showSwitch=switchNeeded && m.confirm===s.id && !s.connected;
  hide('switchMode', !showSwitch);
  hide('switchHint', !switchNeeded);
  hide('fluxerHint', !(s?.fluxer && !s.connected));
  $('join').firstChild.nodeValue=s?.connected?(m.joining?'Cancel join ':'Disconnect '):m.joining?'Connecting… ':showSwitch?'Mode switch required ':switchNeeded?'Review mode switch ':s?.fluxer?'Join with Fluxer ':'Join ';
  hide('join', !!showSwitch);
  buttons();
}
function row(it){
  const s=it.server, btn=el('button','row'+(s&&!s.compatible?' old':''));
  btn.type='button';btn.dataset.server=it.key;
  const what=el('span','what');
  if(s?.favourite)what.append(icon(STAR,'fav'));
  what.append(el('strong','',it.name),el('small','',it.visit&&ui.tab==='history'?(it.description?ago(it.visit.at)+' · '+it.description:ago(it.visit.at)):s?(s.compatible?it.description:'Needs another FasterMP version'):it.description));
  const tags=el('span','row-tags');for(const t of (it.tags||[]).slice(0,2))tags.append(el('span','',t));
  const p=s?ping(s.ping):{text:'',cls:''};
  btn.append(tile(it.name,'',s?.id),what,tags,el('span','ping '+p.cls,p.text),el('span','players',s?s.players+' / '+s.capacity:''));
  btn.onclick=()=>{ui.selected=it.key;renderSelection();};
  btn.onfocus=()=>{
    if(document.documentElement.dataset.sixmInput!=='pad'||ui.selected===it.key)return;
    ui.selected=it.key;renderSelection();
  };
  return btn;
}
function card(it){
  const s=it.server, btn=el('button','card');
  btn.type='button';btn.dataset.pick=it.key;
  const what=el('span','what');what.append(el('strong','',it.name),el('small','',(it.visit.direct?'Joined by address · ':'Played ')+ago(it.visit.at)));
  const p=s?ping(s.ping):{text:'',cls:''};
  btn.append(tile(it.name,'',s?.id),what,el('span','ping '+p.cls,p.text),el('span','players',s?s.players+' / '+s.capacity:''));
  btn.onclick=()=>{ui.selected=it.key;renderSelection();};
  return btn;
}
// Most popular: the three listed servers with the most players right now, one at a time.
// The line along the card's foot fills over 5 seconds, then the next slides in; it waits
// while the pointer or the pad is on the card.
const pop={keys:[],at:0};
const POP_TIME=5000;
function popCard(s,rank){
  const it=serverItem(s), btn=el('button','card pop');
  btn.type='button';btn.dataset.pick=it.key;
  const what=el('span','what');what.append(el('strong','',it.name),el('small','',s.players+' playing'+(it.tags?.length?' · '+it.tags.slice(0,2).join(' · '):'')));
  const p=ping(s.ping);
  btn.append(el('span','rank','#'+rank),tile(it.name,'',s.id),what,el('span','ping '+p.cls,p.text),el('span','players',s.players+' / '+s.capacity));
  btn.onclick=()=>{ui.selected=it.key;renderSelection();};
  btn.classList.toggle('selected',ui.selected===it.key);
  return btn;
}
// The clock runs only while shown (one server: hidden); a card kept when a
// second server comes is unhidden, and its clock starts then.
function popTimer(card,many){
  const bar=el('span','pop-time');card.append(bar);
  bar.hidden=!many;
  bar.style.animationDuration=POP_TIME+'ms';
  bar.addEventListener('animationend',()=>{if(!$('app').hidden&&card.isConnected&&!card.classList.contains('leave')&&pop.keys.length>1)showPopular(1);});
}
function showPopular(step){
  const stage=$('popular'), list=pop.keys.map(listed).filter(Boolean);
  if(!list.length){stage.replaceChildren();$('popularDots').replaceChildren();return;}
  pop.at=((pop.at+(step||0))%list.length+list.length)%list.length;
  const next=popCard(list[pop.at],pop.at+1), old=stage.querySelector('.pop:not(.leave)');
  if(!step&&old&&old.dataset.pick===next.dataset.pick){
    // The same server with fresh numbers: keep its card, and its timer running.
    const bar=old.querySelector('.pop-time');
    for(const n of [...old.childNodes])if(n!==bar)n.remove();
    for(const n of [...next.childNodes])old.insertBefore(n,bar);
    old.classList.toggle('selected',next.classList.contains('selected'));
    if(bar)bar.hidden=list.length<2;
  }else{
    popTimer(next,list.length>1);
    if(step&&old&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
      old.classList.add('leave');next.classList.add('enter');stage.append(next);
      setTimeout(()=>old.remove(),560);
    }else stage.replaceChildren(next);
  }
  $('popularDots').replaceChildren(...list.map((_,i)=>el('i',i===pop.at?'on':'')));
}
const popularKeys=()=>(ui.model?.servers||[]).filter(s=>s.players>0&&s.compatible!==false).sort((a,b)=>b.players-a.players||a.name.localeCompare(b.name)).slice(0,3).map(s=>s.id);
function renderPopular(){
  const top=popularKeys();
  hide('popularBox',!top.length);
  const cur=pop.keys[pop.at];pop.keys=top;pop.at=Math.max(0,top.indexOf(cur));
  showPopular(0);
}
function renderNews(){
  const news=Array.isArray(ui.model.news)?ui.model.news:[];
  hide('newsBox',!news.length);
  const box=$('news');box.replaceChildren();
  for(const n of news){
    const a=el('article'),date=el('div','date'),d=new Date((n.date||'')+'T12:00:00Z'),body=el('div');
    if(!isNaN(d)){date.append(el('div','day',String(d.getUTCDate()).padStart(2,'0')),el('div','month',d.toLocaleDateString('en-GB',{month:'short',timeZone:'UTC'})));}
    body.append(el('h3','',n.title));if(n.body)body.append(el('p','',n.body));
    a.append(date,body);box.append(a);
  }
}
function items(){
  const m=ui.model, q=$('search').value.trim().toLocaleLowerCase();
  const match=it=>!q||[it.name,it.description,...(it.tags||[]),it.server?modeName(it.server.mode):''].join(' ').toLocaleLowerCase().includes(q);
  if(ui.tab==='history')return history().map(visitItem).filter(match);
  return m.servers.filter(s=>(ui.filter==='all'||s.mode===ui.filter)&&(ui.tab!=='favourites'||s.favourite)).map(serverItem).filter(match);
}
// Settings is the game's own screen: the browser comes back when the game sends it.
const inSettings=()=>shell.current()==='rebinds';
function leaveSettings(then){ui.after=then||null;window.SixMRebinds?.leave('browser');}
function setTab(tab){
  if(!TABS.includes(tab))return;
  if(shell.current()==='guide')shell.back();
  ui.tab=tab;
  document.querySelectorAll('[data-tab]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.tab===tab)));
  if(inSettings())return leaveSettings(tab==='direct'?'direct':null);
  render();
  if(tab==='direct')$('address').focus({preventScroll:true});
}
// The footer: every listed server, and everyone playing on them.
function footerCount(m){
  const servers=m.total ?? m.servers.length;
  const players=m.servers.reduce((n,x)=>n+(Number.isFinite(x.players)&&x.players>0?x.players:0),0);
  const count=(n,one,many)=>n.toLocaleString('en-GB')+' '+(n===1?one:many);
  return count(servers,'server','servers')+' · '+players.toLocaleString('en-GB')+' playing';
}
function render() {
  const m = ui.model; if (!m) return;
  ui.visible = ui.tab==='direct'?[]:items();
  // Join and Disconnect act on the selection, so it is always one on screen: in the
  // list, the Continue card or Most popular. One a search or tab hides is let go for the
  // server to continue on, then the first one shown, else none (and Join is off).
  const cont=history()[0]&&visitItem(history()[0]).key;
  const shown=k=>!!k&&(k===cont||popularKeys().includes(k)||ui.visible.some(it=>it.key===k));
  if (!active()||!shown(ui.selected)) ui.selected = cont || ui.visible[0]?.key || null;
  const list = $('list'), prev = list.scrollTop, focus = document.activeElement?.dataset?.server;
  list.replaceChildren(...ui.visible.map(row));
  list.scrollTop=prev;
  if (focus) Array.from(list.children).find(b=>b.dataset.server===focus)?.focus({preventScroll:true});
  renderPopular();
  const recent=history().slice(0,1);
  hide('recentBox',!recent.length);
  $('recent').replaceChildren(...recent.map(v=>card(visitItem(v))));
  renderNews();
  const direct=ui.tab==='direct';
  hide('directForm',!direct);hide('list',direct);hide('listLabel',direct);
  hide('empty', direct || ui.visible.length!==0);
  txt('listName',{servers:'All servers',favourites:'Favourites',history:'History',direct:'Direct connect'}[ui.tab]);
  txt('listCount',direct?'':String(ui.visible.length));
  $('directory').querySelector('.query').hidden=direct;
  const q=$('search').value.trim();
  const [title,copy]=m.reading&&!m.servers.length?['Checking the server list…','The servers will appear here.']:
    ui.tab==='favourites'&&!q?(m.servers.some(s=>s.favourite)?['None in this mode','Try another mode.']:['No favourites yet','Star a server to keep it here.']):
    ui.tab==='history'&&!q?['Nothing played yet','The servers you join show up here.']:
    m.error&&!m.servers.length?['Server list unavailable','Refresh to try again.']:
    m.servers.length?['No matching servers','Try another mode or clear your search.']:['No servers listed','Try refreshing in a moment.'];
  txt('emptyTitle',title);txt('emptyCopy',copy);
  renderSelection();
  header(m);
  document.querySelectorAll('[data-talk-key]').forEach(el=>{el.textContent=m.talkKey||'Unbound';});
  // The address the Fluxer buttons open, as they open it.
  if(typeof m.community==='string')document.querySelectorAll('[data-community]').forEach(el=>{el.textContent=m.community.replace(/^https:\/\//,'');});
  txt('status',m.progress || m.note || (m.error?'Couldn’t refresh the server list. Showing the last one.':m.reading?'Refreshing the server list…':footerCount(m)));
  const welcome=!!m.setup, files=m.files;
  shell.setBase(files?'files':welcome?'welcome':'directory');
  const readingGuide=shell.current()==='guide';
  $('guideOpen').setAttribute('aria-expanded',String(readingGuide));
  // Welcome, with or without its Guide open: only the name and Fluxer, no
  // tabs, Settings or account (Settings can't open before there is a name).
  $('app').classList.toggle('is-welcome',welcome||!!files);
  $('settingsOpen').disabled=welcome||!!files;$('account').disabled=welcome||!!files;
  if(files)renderFiles(files);
  if (welcome) {
    const setup=m.setup,target=setup.target || '',key=target || 'startup';
    txt('welcomeTitle',target?'Choose a character name':'Welcome to FasterMP');
    txt('welcomeCopy',target?'Pick the name other players will see in '+target+'.':'Pick the name other players will see. FasterMP remembers it on this installation.');
    $('saveName').firstChild.nodeValue=m.joining?'Joining... ':target?'Save name and join ':'Save name and browse ';
    txt('cancelName',target?'Back':'Not now');
    txt('status',m.joining?'Connecting to the server...':'Your name is saved here. Servers check availability when you join.');
    if(ui.setupKey!==key){
      ui.nameError='';ui.setupKey=key;$('character').value=setup.name || '';
      // A controller starts on Fluxer, the way we recommend; a keyboard on the name box.
      const pad=document.documentElement.dataset.sixmInput==='pad'&&!(m.fluxer?.waiting||m.fluxer?.finishing||m.fluxer?.account);
      if(!readingGuide)(pad?$('welcomeFluxer'):$('character')).focus({preventScroll:true});
    }
    nameFeedback();
    welcomeFluxer(m.fluxer||{});
  } else {ui.setupKey=null;ui.nameError='';}
  buttons();
}
// A server's files waiting for the player's yes: what comes, and what each answer means.
function renderFiles(f){
  const count=f.files===1?'1 file':f.files+' files';
  txt('filesTitle',f.required?'Files needed to join':'Download files?');
  txt('filesCopy','This server sends '+count+' ('+f.size+') for its resources. Your game checks each one before it uses it.');
  txt('filesThen',f.required?'You need them to join. Leave if you’d rather not download them.':
    'You can play without them, but parts of the server may look different.');
  hide('filesWithout',!!f.required);
  if(ui.filesCode!==f.code){ui.filesCode=f.code;$('filesDownload').focus({preventScroll:true});}
}
const answerFiles=choice=>{const f=ui.model?.files;if(f&&!ui.pending)void action('files',{choice,code:f.code});};
$('filesDownload').onclick=()=>answerFiles('download');
$('filesWithout').onclick=()=>answerFiles('without');
$('filesLeave').onclick=()=>answerFiles('leave');
$('filesLater').onclick=()=>void action('close');
// The welcome's Fluxer choice: sign in, and the game takes the Fluxer name as the character
// name and carries on (to the server picked, if one was).
function welcomeFluxer(f){
  const busy=f.waiting||f.finishing, note=$('welcomeFluxerNote');
  txt('welcomeFluxerText',f.finishing?'Finishing sign-in…':f.waiting?'Signing in…':f.account?'Use my Fluxer name':f.failed?'Try Fluxer again':'Sign in with Fluxer');
  hide('welcomeFluxerCancel',!busy);
  note.classList.toggle('failed',!!(f.failed&&!busy&&!f.account));
  txt('welcomeFluxerNote',busy?'Your web browser has opened Fluxer. Come back here once you have signed in.':
    f.account&&!f.nameFits?'Signed in as '+f.account+', but that name can’t be a character name here. Enter one below.':
    f.account?'Signed in as '+f.account+'.':
    f.failed?f.failed:
    'Your Fluxer name becomes your character name, and you can join servers that ask for Fluxer.');
  $('welcomeFluxer').disabled=ui.pending||!!ui.model?.joining||busy||!!(f.account&&!f.nameFits);
}
async function signInFromWelcome(){
  if(ui.pending)return;
  const reply=await action('fluxer-account');
  if(reply?.note&&!ui.model?.setup)txt('status',reply.note);
}
function join(){
  const it=active();if(!it||ui.pending)return;
  const s=it.server;
  if(!s){void action('rejoin',{index:it.visit.index});return;}
  if(s.connected){void action('disconnect',{id:s.id});return;}
  void action('join',s.fluxer?{id:s.id,fluxer:true}:{id:s.id});
}
// The star turns at once; if the game could not save it, it turns back (the
// game sends no new model then: for it, nothing changed).
async function favourite(){
  const s=active()?.server;if(!s||ui.pending)return;
  const was=!!s.favourite;s.favourite=!was;render();
  const reply=await action('favourite',{id:s.id,on:!was});
  if(reply?.ok)return;
  const now=ui.model?.servers.find(x=>x.id===s.id);
  if(now&&now.favourite===!was){now.favourite=was;render();}
}
window.addEventListener('message',({data})=>{
  // The game hides the page a moment after this: it fades out meanwhile.
  if (data?.type === 'sixm-directory-closing') { document.body.classList.add('closing'); return; }
  if (typeof data?.type === 'string' && data.type !== 'sixm-directory-park' && data.type !== 'sixm-picture') document.body.classList.remove('closing');
  if(data?.type==='sixm-rebinds'){
    hide('app',false);shell.setBase('rebinds');window.SixMRebinds?.show(data);header(data);return;
  }
  // The Fluxer picture comes apart from the model: it would make that too big.
  if(data?.type==='sixm-picture'){ui.picture=typeof data.picture==='string'?data.picture:'';header(ui.header);return;}
  // A server's icon, one a message (PNG only); null: back to the initials.
  if(data?.type==='sixm-icon'){
    if(typeof data.id!=='string')return;
    if(typeof data.icon==='string'&&data.icon.startsWith('data:image/png;base64,'))ICONS.set(data.id,data.icon);else ICONS.delete(data.id);
    document.querySelectorAll('.tile[data-icon]').forEach(t=>{if(t.dataset.icon===data.id)showIcon(t);});
    return;
  }
  if (data?.type === 'sixm-directory-park') {
    window.SixMRebinds?.hide();
    window.SixMPad?.dismiss(false,false);
    hide('app',true);shell.reset();actions.reset();ui.pending=false;pop.keys=[];pop.at=0;$('popular').replaceChildren();ICONS.clear();
    ui.model=null; ui.building=null; ui.visible=[]; ui.picture=''; ui.header=null; ui.setupKey=null; ui.nameError=''; ui.selected=null; ui.tab='servers'; ui.after=null;
    document.querySelectorAll('[data-tab]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.tab==='servers')));
    txt('directError','');
    // Welcome's hidden header isn't left for Settings, which may open next without a model.
    $('app').classList.remove('is-welcome');$('settingsOpen').disabled=false;$('account').disabled=false;
    return;
  }
  if (data?.type === 'sixm-directory-start') {
    ui.building={...data,servers:[]}; return;
  }
  if (data?.type === 'sixm-directory-part') {
    if(!ui.building || !Array.isArray(data.servers)) return;
    ui.building.servers.push(...data.servers);
    if(data.done){ ui.model=ui.building; ui.building=null; keepIcons(ui.model.servers); window.SixMRebinds?.hide(); hide('app',false); render(); afterSettings(); }
    return;
  }
  if(data?.type!=='sixm-directory' || !Array.isArray(data.servers))return;
  // The browser is back: Settings starts afresh next time it opens.
  ui.model=data; keepIcons(data.servers); window.SixMRebinds?.hide(); hide('app',false);render();afterSettings();
});
// What was asked for from Settings, once the browser is back.
function afterSettings(){
  const then=ui.after;ui.after=null;
  if(then==='guide'&&shell.current()!=='guide')guide(true);
  else if(then==='direct')$('address').focus({preventScroll:true});
}
document.querySelectorAll('[data-filter]').forEach(b=>b.onclick=()=>{
  ui.filter=b.dataset.filter;
  document.querySelectorAll('[data-filter]').forEach(x=>x.setAttribute('aria-pressed',String(x===b)));
  render();
});
document.querySelectorAll('[data-tab]').forEach(b=>b.onclick=()=>setTab(b.dataset.tab));
$('search').oninput=render;
$('refresh').onclick=()=>action('refresh');
$('close').onclick=()=>action('close');$('cancelName').onclick=back;
$('guideOpen').onclick=()=>inSettings()?leaveSettings('guide'):guide(shell.current()!=='guide');
$('settingsOpen').onclick=()=>{if(!inSettings())action('settings');};
// The account button: signed out, it signs in with Fluxer and the Fluxer name becomes
// the player's. Signed in, it opens Settings on General, where the name is changed.
$('account').onclick=async()=>{
  const f=ui.header?.fluxer;if(f?.waiting||f?.finishing)return;
  if(f?.account)return inSettings()?window.SixMRebinds?.section('general'):void action('settings');
  if(inSettings())return window.SixMRebinds?.fluxer('fluxer-account');
  const reply=await action('fluxer-account');
  if(reply?.note)txt('status',reply.note);
};
// LB and RB: the next tab along the header, Settings and the Guide included.
function headerStep(dir){
  const here=inSettings()?'settings':shell.current()==='guide'?'guide':ui.tab;
  const next=HEADER[(HEADER.indexOf(here)+dir+HEADER.length)%HEADER.length];
  if(next==='settings'){if(shell.current()==='guide')guide(false);$('settingsOpen').click();return;}
  if(next==='guide'){if(inSettings())leaveSettings('guide');else if(shell.current()!=='guide')guide(true);return;}
  setTab(next);
  // An empty Favourites or History has no row: the focus goes to its tab.
  if(next!=='direct')($('list').querySelector('.selected')||document.querySelector('[data-tab="'+next+'"]'))?.focus({preventScroll:true});
}
window.SixMHeaderStep=headerStep;
$('guideFluxer').onclick=$('fluxerCard').onclick=()=>void community();
// A picture that won't load shows the initial instead.
$('accountPicture').onerror=()=>{hide('accountPicture',true);hide('accountInitial',false);};
document.querySelectorAll('[data-topic]').forEach(b=>b.onclick=()=>topic(b.dataset.topic));
$('guideBack').onclick=()=>guide(false);
$('join').onclick=join;
$('favourite').onclick=favourite;
$('switchMode').onclick=()=>{const s=active()?.server;if(s)void action('switch',{id:s.id});};
function direct(){
  if(ui.pending||ui.model?.joining)return;
  const address=$('address').value.trim();
  if(!/^.+:\d{1,5}$/.test(address)){txt('directError','Enter the address as host:port.');$('address').focus();return;}
  txt('directError','');
  void action('direct',{address,fingerprint:$('fingerprint').value.trim()});
}
$('directJoin').onclick=direct;
$('directForm').onsubmit=e=>{e.preventDefault();direct();};
for(const id of ['address','fingerprint'])$(id).addEventListener('keydown',e=>{
  if(e.key==='Enter'&&!e.isComposing&&e.keyCode!==229){e.preventDefault();if(!e.repeat)direct();}
});
$('character').oninput=()=>{
  ui.nameError='';
  $('character').setAttribute('aria-invalid','false');
  txt('nameFeedback','');
};
function submitName(){
  const input=$('character');
  if(!ui.model?.setup || ui.model.joining || ui.pending)return;
  if(!validCharacterName(input.value)){
    ui.nameError='Use 3 to 16 characters, no double spaces, and not Player or Unnamed.';
    nameFeedback();input.focus();return;
  }
  ui.nameError='';nameFeedback();
  void action('name',{name:input.value.trim()});
}
$('nameForm').onsubmit=e=>{e.preventDefault();submitName();};
$('saveName').onclick=submitName;
$('welcomeFluxer').onclick=()=>void signInFromWelcome();
$('welcomeFluxerCancel').onclick=()=>void action('fluxer-cancel');
$('character').addEventListener('keydown',e=>{
  if(e.key==='Enter'&&!e.isComposing&&e.keyCode!==229){e.preventDefault();if(!e.repeat)submitName();}
});
function step(down){
  if(!ui.visible.length)return;
  const i=ui.visible.findIndex(s=>s.key===ui.selected);
  ui.selected=ui.visible[i<0?0:(i+(down?1:-1)+ui.visible.length)%ui.visible.length].key;renderSelection();
  Array.from($('list').children).find(b=>b.dataset.server===ui.selected)?.scrollIntoView({block:'nearest'});
}
window.addEventListener('keydown',e=>{
  if(!ui.model||e.repeat||shell.current()==='rebinds')return;
  if(e.key==='Escape'){e.preventDefault();back();return;}
  if(e.key.toUpperCase()===(ui.model.closeKey || 'F7').toUpperCase()){e.preventDefault();void action('close-key');return;}
  if(shell.current()==='guide'||ui.model.setup||ui.model.files||SixMMenu.editable(e.target))return;
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
    e.preventDefault();step(e.key==='ArrowDown');
  } else if(e.key==='Enter' && e.target.tagName!=='BUTTON' && !$('join').disabled && !$('join').hidden) {
    e.preventDefault();$('join').click();
  }
});


window.SixMPad?.bind($('app'),{
  preferred:()=>ui.model?.files?$('filesDownload'):ui.model?.setup?(!$('welcomeFluxer').disabled?$('welcomeFluxer'):$('character')):ui.tab==='direct'?$('address'):$('list').querySelector('.selected'),
  keyboard:el=>({nameOnly:el===$('character')}),
  back,
  handle(control,active){
    if(!ui.model||shell.current()==='rebinds')return true;if(control==='back')return false;
    // The files question: left and right go between its buttons, Accept presses one.
    if(ui.model.files){
      const row=['filesDownload','filesWithout','filesLeave','filesLater'].map($).filter(b=>!b.hidden&&!b.disabled);
      const i=row.indexOf(active);
      if(control==='left'||control==='right'||control==='up'||control==='down')
        row[Math.max(0,Math.min(row.length-1,(i<0?0:i)+(control==='right'||control==='down'?1:-1)))]?.focus();
      else if(control==='accept')(i<0?row[0]:active)?.click();
      return true;
    }
    if(control==='tertiary'){guide(shell.current()!=='guide');return true;}
    if((control==='page_up'||control==='page_down')&&!ui.model.setup){headerStep(control==='page_down'?1:-1);return true;}
    if(shell.current()==='guide'){
      // Up and down go through the topics; Accept presses a button on the page.
      if(control==='up'||control==='down'){
        const i=TOPICS.indexOf(ui.topic),next=TOPICS[Math.max(0,Math.min(TOPICS.length-1,i+(control==='down'?1:-1)))];
        topic(next);document.querySelector('[data-topic="'+next+'"]')?.focus({preventScroll:true});
      } else if(control==='right')document.querySelector('[data-page]:not([hidden]) button')?.focus();
      else if(control==='left')document.querySelector('[data-topic][aria-pressed=true]')?.focus();
      else if(control==='accept'&&active?.tagName==='BUTTON'&&$('guide').contains(active))active.click();
      return true;
    }
    if(control==='secondary'&&!ui.model.setup){$('settingsOpen').click();return true;}
    if(!ui.model.setup&&ui.tab!=='direct'&&(control==='up'||control==='down')&&
        (active?.dataset?.server||!$('app').contains(active)||active.closest('[hidden]'))){
      const rows=Array.from($('list').children);
      const index=rows.findIndex(row=>row.dataset.server===(active?.dataset?.server||ui.selected));
      const next=rows[Math.max(0,Math.min(rows.length-1,index+(control==='down'?1:-1)))];
      if(next){
        ui.selected=next.dataset.server;renderSelection();
        next.focus({preventScroll:true});next.scrollIntoView({block:'nearest'});
      }
      return true;
    }
    if(control==='accept'&&!ui.model.setup&&ui.tab!=='direct'&&
        (active?.dataset?.server||!$('app').contains(active)||active.closest('[hidden]'))){
      if(ui.pending)return true;
      if(active?.dataset?.server){ui.selected=active.dataset.server;renderSelection();}
      const next=$('switchMode').hidden?$('join'):$('switchMode');
      if(!next.disabled){next.focus();next.scrollIntoView({block:'nearest'});next.click();}
      return true;
    }
    return false;
  },
});
