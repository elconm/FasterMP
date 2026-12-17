/* Shared browser-side menu primitives. Native FasterMP owns input capture. */
(() => {
  'use strict';
  const editable=target=>!!target?.closest?.('input, select, textarea, [contenteditable="true"]');
  function createShell(root){
    const parts=[...root.querySelectorAll('[data-menu-screen]')];
    const names=new Set(parts.map(p=>p.dataset.menuScreen));
    let base=null,stack=[],openers=[];
    const current=()=>stack.at(-1)||base;
    function show(){root.dataset.menuRoute=current()||'';for(const p of parts)p.hidden=p.dataset.menuScreen!==current();}
    function focus(el){if(!el?.isConnected||el.closest('[hidden]'))return false;el.focus({preventScroll:true});return true;}
    function focusScreen(){for(const p of parts){if(!p.hidden&&focus(p.querySelector('[data-menu-focus]')))return;}}
    return Object.freeze({
      current,
      setBase(name){if(!names.has(name))return false;if(base!==name){base=name;stack=[];openers=[];}show();return true;},
      push(name,from=document.activeElement){if(!base||!names.has(name)||name===base||stack.includes(name))return false;stack.push(name);openers.push(from);show();focusScreen();return true;},
      back(){if(!stack.length)return false;stack.pop();const from=openers.pop();show();if(!focus(from))focusScreen();return true;},
      reset(){base=null;stack=[];openers=[];show();},
    });
  }
  function createActions({onBusy,onError,request}={}){
    let epoch=0,busy=false;
    const transport=request||(async(route,data)=>{
      const r=await fetch('/'+route,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
      if(!r.ok)throw new Error('menu callback failed');return r.json();
    });
    return Object.freeze({
      reset(){epoch++;busy=false;},
      async run(route,body={}, {interrupt=false}={}){
        if((busy&&!interrupt)||!/^[a-z][a-z0-9_.-]{0,95}$/.test(route))return;
        const own=++epoch;busy=true;onBusy?.(true);
        try{const result=await transport(route,body);if(own===epoch&&result?.error)onError?.(route,result.error);return own===epoch?result:undefined;}
        catch(_){if(own===epoch)onError?.(route,'Could not contact FasterMP. Try again or open Classic view.');}
        finally{if(own===epoch){busy=false;onBusy?.(false);}}
      },
    });
  }
  Object.defineProperty(window,'SixMMenu',{value:Object.freeze({createShell,createActions,editable})});
})();
