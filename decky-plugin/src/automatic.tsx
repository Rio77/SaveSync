import {subscribeProgress,label,beginBatch,endBatch} from "./activity";
import {spanish} from "./i18n";
import React,{useState,useEffect} from "react";
import {callable,toaster} from "@decky/api";
import {Router,ToggleField,PanelSection,PanelSectionRow} from "@decky/ui";
import {GameRecord,SyncOutcome,getStatus} from "./api";
import {useI18n} from "./i18n";

type Prefs={enabled:boolean;favorites:boolean;startup:boolean;refresh:boolean;exit:boolean;notify:boolean;excluded:string[]};
const background=callable<[boolean],GameRecord[]>("background_games");
const settings=callable<[Prefs|null],Prefs>("auto_settings");
const active=callable<[boolean],boolean>("game_active");
const transfer=callable<[string,string,string,string,string],SyncOutcome|{error:string}>("automatic_game");
let prefs:Prefs|undefined;
let games:GameRecord[]=[];
let last=0, stopped=false;
const pending=new Set<number>();
let listening=false;
let marker=Promise.resolve();
function block(value:boolean){
  marker=marker.catch(()=>{}).then(async()=>{await active(value)});
  return marker;
}
let queue=Promise.resolve();
const sessions=new Set<number>();
const timers=new Map<number,number>();
const toast=(body:string)=>toaster.toast({title:"SaveSync",body});
function currentId(){
 try{return Number(Router.MainRunningApp?.appid||0)}catch{return -1}
}
const running=()=>sessions.size>0||currentId()!==0;
const runtimeMatches=(g:GameRecord,id:number)=>[g.steam_app_id,g.shortcut_app_id].some(app=>app!=null&&(app>>>0)===(id>>>0));
const eligible=(g:GameRecord)=>prefs?.enabled && g.save_path && !g.is_hidden && (!prefs.favorites||g.is_favorite)&& !prefs.excluded.includes(g.game_id);
const changed=()=>window.dispatchEvent(new Event("savesync-update"));
async function save(next:Prefs){
  try{prefs=await settings(next);await block(running());changed()}catch(e){toast(String(e))}
}
export function exclusion(g:GameRecord,es:boolean){
 const excluded=prefs?.excluded.includes(g.game_id);
 return {id:"automatic",label:excluded?(es?"Permitir sincronización automática":"Allow auto-sync"):(es?"Excluir de sincronización automática":"Exclude from auto-sync"),disabled:!prefs,
 onSelect:()=>{if(prefs) void save({...prefs,excluded:excluded?prefs.excluded.filter(id=>id!==g.game_id):[...prefs.excluded,g.game_id]})}};
}
export function AutoPanel(){
 const {isEs}=useI18n();
 const [p,set]=useState(prefs);
 useEffect(()=>{const update=()=>set(prefs);window.addEventListener("savesync-update",update); update();return ()=>window.removeEventListener("savesync-update",update)},[]);
 if(!p)return null;
 const row=(key:Exclude<keyof Prefs,"excluded">,es:string,en:string)=><PanelSectionRow><ToggleField label={isEs?es:en} checked={p[key]} onChange={v=>void save({...p,[key]:v})}/></PanelSectionRow>;
 return <PanelSection title="SaveSync">
 {row("enabled","Sincronización automática","Automatic sync")}
 {p.enabled&&<>
 {row("favorites","Solo favoritos","Favorites only")}
 {row("startup","Al iniciar o abrir SaveSync","On plugin load or open")}
 {row("refresh","Al pulsar Actualizar","On manual refresh")}
 {row("exit","Subir al cerrar el juego","Upload on game exit")}
 {!listening&&p.exit&&<div>{isEs?"Steam no ofrece avisos de cierre. Usá Actualizar.":"Steam exit events unavailable. Use Refresh."}</div>}
 {row("notify","Notificaciones","Notifications")}
 </>}
 </PanelSection>
}
export function remember(list:GameRecord[]){games=list}
export function automate(event:"startup"|"refresh"|"exit",id?:number){
 queue=queue.then(async()=>{
  if(stopped||!prefs?.enabled||!prefs[event])return;
  if(running()){if(event==="exit"&&id)pending.add(id);return;}
  if(event==="startup"&&Date.now()-last<2000)return;
  if(event!=="exit")last=Date.now();
  else {
    const inventory=await background(false);
    if(inventory.length)remember(inventory);
  }
  const targets=games.filter(g=>eligible(g)&&(id===undefined||runtimeMatches(g,id)));
  if(!targets.length||!(await getStatus()).connected)return;
  const multiple=targets.filter(g=>event==="exit"||["upload","download"].includes(g.planned_direction)).length>1;
  let completed=0;
  beginBatch(multiple);
  try{for(const g of targets){
    if(stopped||running()||!prefs.enabled||!prefs[event]){if(running()&&event==="exit"&&id)pending.add(id);break;}
    if(!eligible(g))continue;
    if(event!=="exit" && !["upload","download"].includes(g.planned_direction)){
      if(prefs.notify && (g.planned_direction==="conflict"||g.planned_direction==="unverified")&&g.remote)toast(g.name+" · "+label(g.planned_direction));
      continue;
    }
    await block(running());
    if(stopped||running())break;
    const out=await transfer(g.game_id,g.save_path!,g.name,event,event==="exit"?"upload":g.planned_direction);
    if("error" in out){if(prefs.notify&&!["Unchanged","No save"].includes(out.error))toast(g.name+" · "+out.error);continue}
    if(out.replaced)completed++;
    if(prefs.notify&&out.direction!=="up_to_date"&&(!multiple||!out.replaced))
      toast(g.name+" · "+label(out.replaced?out.direction+"ed":out.direction));
    games=games.map(item=>item.game_id===g.game_id?{...item,local:out.local,remote:out.remote,backup:out.backup,planned_direction:out.next_direction}:item);
    window.dispatchEvent(new CustomEvent("savesync-games",{detail:out}));
  }}finally{
    endBatch();
    if(multiple&&completed&&prefs?.notify)toast((spanish()?"Partidas sincronizadas · ":"Saves synced · ")+completed);
  }
 }).catch(e=>{if(prefs?.notify)toast(String(e))});
 return queue;
}
export function start(){
 stopped=false;
 const unsubscribe=subscribeProgress(()=>prefs?.notify??true);
 let sub:{unregister:()=>void}|undefined;
 let previous=currentId()>>>0;
 let idleTicks=0;
 function transition(id:number,active:boolean){
   if(!id||id===0xffffffff)return;
   window.clearTimeout(timers.get(id));timers.delete(id);
   if(active){sessions.add(id);pending.delete(id);}
   else{
     sessions.delete(id);
     if(prefs?.enabled&&prefs.exit){
       timers.set(id,window.setTimeout(()=>{timers.delete(id);pending.add(id);flush()},5000));
     }
   }
   if(prefs?.enabled)void block(running()).catch(console.warn);
 }
 function flush(){
   if(running()||stopped)return;
   for(const id of pending){pending.delete(id);void automate("exit",id);}
 }
 try{
 sub=(window as any).SteamClient?.GameSessions?.RegisterForAppLifetimeNotifications?.(({unAppID,bRunning}:{unAppID:number;bRunning:boolean})=>transition(Number(unAppID)>>>0,bRunning));
 listening=true;
 }catch(e){console.warn(e)}
 // A shortcut can remain mounted and Steam sometimes omits lifetime events.
 // Read only the in-memory foreground ID, never scan disks on this timer.
 const poll=window.setInterval(()=>{
   if(!prefs?.enabled)return;
   const raw=currentId();if(raw===-1)return;
   const now=raw>>>0;
   idleTicks=now===0?idleTicks+1:0;
   if(idleTicks>=4&&sessions.size){
     for(const id of Array.from(sessions))transition(id,false);
   }
   if(now!==previous){
     if(previous&&!pending.has(previous)&&!timers.has(previous))transition(previous,false);
     if(now)transition(now,true);
     previous=now;
   }
   flush();
 },3000);
 void (async()=>{
   prefs=await settings(null);if(stopped)return;changed();
   await block(running());
   if(prefs.enabled && (prefs.exit||prefs.startup)&&!games.length&&!running()){
     const list=await background(prefs.startup);if(!games.length)remember(list);await automate("startup");
   }
 })().catch(console.warn);
 return ()=>{window.clearInterval(poll);pending.clear();unsubscribe();stopped=true;sub?.unregister();timers.forEach(t=>window.clearTimeout(t));timers.clear();sessions.clear();void block(true).catch(console.warn)};
}
