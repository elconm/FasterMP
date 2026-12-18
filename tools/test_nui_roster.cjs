const assert=require('node:assert/strict'),fs=require('node:fs'),os=require('node:os'),path=require('node:path');
const {spawnSync}=require('node:child_process');
const exe=process.argv[2];
if(!exe)throw Error('Pass the path to Chromium or Chrome.');
const root=path.resolve(__dirname,'..'), read=(p)=>fs.readFileSync(path.join(root,p),'utf8');
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),'sixm-pad-smoke-'));
const bridge=read('crates/sixm-nui-host/src/bridge.js')
  .replace('__RESOURCE_NAME__','"smoke"').replace('__RESOURCE_ORIGIN__','location.origin')
  // Replace only transport. The controller bridge and actual menu scripts run unchanged.
  .replace('window.fetch = async function(input, init) {','window.fetch = async function(input, init) { return window._handle(input,init);');
const common=String.raw`
const by=id=>document.getElementById(id), sent=[];
window._handle=async(route,init)=>{sent.push([route,JSON.parse(init.body)]);return {ok:true,json:async()=>({ok:true})};};
const post=data=>dispatchEvent(new MessageEvent('message',{data}));
const pad=action=>post({type:'sixm-controller',action});
const assert=(x,message)=>{if(!x)throw Error(message);};
`;
// `swap`: files to use instead of the repo's, by path (a host's edited ones).
function check(entry,body,label,swap={}){
  const base=path.posix.dirname(entry), file=p=>swap[p]??read(p);
  const inline=file(entry)
    .replace(/<link rel="stylesheet" href="([^"]+)">/g,(_,s)=>'<style>'+file(base+'/'+s)+'</style>')
    .replace(/<script defer src="([^"]+)"><\/script>/g,(_,s)=>'<script>'+ 'document.addEventListener("DOMContentLoaded",()=>{'+file(base+'/'+s)+'\n});</script>')
    .replace('</body>','<script>'+bridge+'\n'+common+'\n'+
      'document.addEventListener("DOMContentLoaded",async()=>{try{'+body+
      '\n document.body.dataset.result="PASS";}catch(e){document.body.dataset.result=e.message;}});</script></body>');
  const p=path.join(tmp,label+'.html');fs.writeFileSync(p,inline);
  const result=spawnSync(exe,['--headless','--disable-gpu','--no-first-run','--no-default-browser-check','--disable-background-networking','--user-data-dir='+path.join(tmp,label),'--virtual-time-budget=1500','--dump-dom',require('node:url').pathToFileURL(p).href],{encoding:'utf8',timeout:25000,windowsHide:true});
  if(result.error)throw result.error;
  if(!/<body[^>]*data-result="PASS"/.test(result.stdout))throw Error(label+': '+(result.stdout.match(/<body[^>]*>/)?.[0]||result.stderr));
  console.log(label+': passed');
}
try{
check('apps/sixm-server/resources/roster/ui/index.html',`
const fake=Array.from({length:500},(_,i)=>({id:i+1,name:i===0?'Self <img src=x>':'Player '+(i+1),self:i===0}));
const part=(id, first, rows)=>post({type:'sixm-roster-part', id, first, rows});
post({type:'sixm-roster-start', id:1, total:fake.length, mode:'free', latency:25});
part(1,1,fake.slice(0,64));
post({type:'sixm-roster-commit', id:1});
assert(by('roster').hidden,'Incomplete snapshots never shown');
for(let i=64;i<fake.length;i+=64)part(1,i+1,fake.slice(i,i+64));
post({type:'sixm-roster-commit', id:1});
assert(!by('roster').hidden,'Roster opens when a complete snapshot arrives');
assert(by('members').children.length===500,'500 members rendered');
assert(by('total').textContent==='500','Count reflects all members');
assert(by('latency').textContent==='Server ping: 25 ms','Real RTT exposed');
assert(!document.querySelector('button#close')&&by('close').hidden,'No close button: the key that opened the list, Esc or B closes it');
assert(by('close-key').textContent===String.fromCharCode(96),'The close hint shows the backtick by default');
assert(by('members').querySelector('[aria-current=true] .label').textContent==='Self <img src=x>','Own name displayed literally');
assert(!by('members').querySelector('img'),'Names do not create markup');
by('search').value='#500';by('search').dispatchEvent(new Event('input'));
assert(by('members').children.length===1,'ID filter');
pad('secondary');
assert(document.querySelector('[role=dialog]'),'Controller can open search keyboard');
pad('back');pad('back');
await Promise.resolve();
assert(sent.length===1&&sent[0][0].endsWith('/roster-close'),'Controller closes via scoped callback');
await new Promise(resolve=>setTimeout(resolve,10));
post({type:'sixm-roster-close'});
assert(by('roster').hidden,'Host close hides roster');
post({type:'sixm-roster-start', id:2, total:1});
part(2,1,fake.slice(0,1));post({type:'sixm-roster-commit',id:2});
dispatchEvent(new KeyboardEvent('keydown',{key:String.fromCharCode(96),code:'Backquote'}));
await Promise.resolve();
assert(sent.length===2,'Backtick closes focused roster');
await new Promise(resolve=>setTimeout(resolve,10));
post({type:'sixm-roster-close'});
// Microphones: one for everyone else, only where there is voice.
const show=(id,rows,voice)=>{post({type:'sixm-roster-start',id,total:rows.length,voice});part(id,1,rows);post({type:'sixm-roster-commit',id});};
const mics=()=>[...by('members').querySelectorAll('.mic:not([hidden])')];
const trio=muted=>[fake[0],{...fake[1],muted},fake[2]];
show(3,trio(),undefined);
assert(mics().length===0,'No microphones without voice');
pad('down');
assert(document.activeElement===by('members'),'Without voice the controller scrolls');
show(4,trio(),true);
assert(mics().length===2,'A microphone for everyone but this player');
assert(mics().every(m=>m.getAttribute('aria-pressed')==='false'),'Nobody is muted yet');
const first=mics()[0];
first.click();await Promise.resolve();
assert(sent.length===3&&sent[2][0].endsWith('/roster-mute')&&sent[2][1].id===2&&sent[2][1].muted===true,'A click asks to mute that player');
first.focus();
show(5,trio(true),true);
assert(mics()[0]===first&&document.activeElement===first,'A new list keeps the button and its focus');
assert(first.getAttribute('aria-pressed')==='true','Muted as the game says');
assert(getComputedStyle(first.querySelector('.slash')).display!=='none','A muted microphone is struck through');
assert(getComputedStyle(mics()[1].querySelector('.slash')).display==='none','The others are not');
pad('down');assert(document.activeElement===mics()[1],'Controller: next microphone');
pad('down');assert(document.activeElement===mics()[1],'Controller: stops at the last');
pad('up');assert(document.activeElement===first,'Controller: back up');
pad('accept');await Promise.resolve();
assert(sent.length===4&&sent[3][1].id===2&&sent[3][1].muted===false,'A unmutes');
show(6,[fake[0],fake[2]],true);
assert(by('members').children.length===2&&document.activeElement===by('members'),'The focus stays in the list when its player leaves');
post({type:'sixm-roster-start',id:7,total:1,closeKey:'F6'});part(7,1,fake.slice(0,1));post({type:'sixm-roster-commit',id:7});
assert(by('close-key').textContent==='F6','The close hint shows the bound key');
assert(by('server').textContent==='FasterMP','Without a server name: FasterMP');
post({type:'sixm-roster-start',id:8,total:1,server:"Tide's place"});part(8,1,fake.slice(0,1));post({type:'sixm-roster-commit',id:8});
assert(by('server').textContent==="Tide's place",'The server name in the header');
assert(!by('members').querySelector('.avatar'),'No letter avatars');
assert(by('members').querySelector('.level').hidden,'No level badge without a level');
post({type:'sixm-roster-start',id:9,total:2});part(9,1,[{...fake[0],level:12},{...fake[1],level:2.5}]);post({type:'sixm-roster-commit',id:9});
const badges=[...by('members').querySelectorAll('.level')];
assert(!badges[0].hidden&&badges[0].textContent==='Lv 12'&&badges[0].title==='Level 12','The level badge');
assert(badges[1].hidden,'A number that is no level shows no badge');
// The key under Esc, named only once its character came (too late, or none
// on this layout): still Backtick.
post({type:'sixm-roster-start',id:10,total:1,closeKey:String.fromCharCode(96)});part(10,1,fake.slice(0,1));post({type:'sixm-roster-commit',id:10});
dispatchEvent(new KeyboardEvent('keydown',{key:'Unidentified',code:'Backquote'}));
await Promise.resolve();
assert(sent.length===5&&sent[4][0].endsWith('/roster-close'),'Backtick closes the roster by its place');
`,'roster');
// A server keeps a host's edited files one by one: the new script with a
// page from before #server and #close-key, and a script that wires #close
// as it loads (1.1's) with the new page.
const page='apps/sixm-server/resources/roster/ui/index.html', script='apps/sixm-server/resources/roster/ui/roster.js';
const shown=`
const one=[{id:1,name:'Self',self:true},{id:2,name:'Other',self:false}];
post({type:'sixm-roster-start',id:1,total:2,mode:'free',latency:25});
post({type:'sixm-roster-part',id:1,first:1,rows:one});post({type:'sixm-roster-commit',id:1});
assert(!by('roster').hidden&&by('members').children.length===2,'The list shows');
`;
check(page,shown,'roster-old-page',{[page]:read(page).replace(/<span id="server">FasterMP<\/span>/,'SixM').replace(/<kbd id="close-key"[^>]*>.<\/kbd>/,'<kbd>`</kbd>')});
check(page,shown,'roster-old-script',{[script]:"document.getElementById('close').addEventListener('click',()=>{});\n"+read(script)});
}finally{fs.rmSync(tmp,{recursive:true,force:true});}
