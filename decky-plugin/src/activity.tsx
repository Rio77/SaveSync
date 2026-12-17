import React,{useEffect,useState} from "react";
import {addEventListener,removeEventListener,callable,toaster} from "@decky/api";
import {Focusable,PanelSection,PanelSectionRow,DialogButton} from "@decky/ui";
import {formatBytes,spanish,useI18n} from "./i18n";

type Progress={id:string;name:string;stage:string;automatic:boolean};
type Entry={id:string;name:string;result:string;at:number;bytes:number;duration_ms:number;device:string;automatic:boolean};
const current=callable<[],Progress|null>("current_progress");
const history=callable<[],Entry[]>("activity");
const labels:Record<string,[string,string]>={
 checking:["Comprobando…","Checking…"],preparing:["Preparando…","Preparing…"],
 upload:["↑ Subiendo a OneDrive…","↑ Uploading to OneDrive…"],
 download:["↓ Descargando…","↓ Downloading…"],verifying:["Verificando…","Verifying…"],
 uploaded:["✓ Guardada en OneDrive","✓ Saved to OneDrive"],
 downloaded:["✓ Partida descargada","✓ Save downloaded"],
 restored:["✓ Backup restaurado","✓ Backup restored"],
 conflict:["Ambas copias cambiaron","Both copies changed"],
 unverified:["Sin verificar","Unverified"],paused:["En pausa","Paused"],
 cloud_error:["Error de OneDrive","OneDrive error"],invalid:["Copia no válida","Invalid save"],
 up_to_date:["Al día","Up to date"],no_save_found:["Sin partida","No save"]
};
export const label=(key:string)=>labels[key]?.[spanish()?0:1]??"Error";
let state:Progress|null=null;
const listeners=new Set<()=>void>();
let batch=false,started=false;
export function beginBatch(multiple:boolean){batch=multiple;started=false}
export function endBatch(){batch=false;started=false}
export function subscribeProgress(notify:()=>boolean){
 let generation=0;
 const onProgress=(p:Progress|null)=>{
   generation++;state=p;
   listeners.forEach(f=>f());
   if(!p||!notify()||!["upload","download"].includes(p.stage))return;
   if(p.automatic&&batch){
     if(!started)toaster.toast({title:"SaveSync",body:spanish()?"Sincronizando partidas…":"Syncing saves…"});
     started=true;
   }else toaster.toast({title:p.name,body:label(p.stage)});
 };
 const handler=addEventListener("savesync_progress",onProgress);
 void current().then(p=>{if(!generation&&p)onProgress(p)}).catch(console.warn);
 return ()=>{generation++;removeEventListener("savesync_progress",handler);state=null;endBatch()};
}
export function useProgress(){
 const [p,set]=useState(state);
 useEffect(()=>{const update=()=>set(state);listeners.add(update);update();return ()=>{listeners.delete(update)}},[]);
 return p;
}
export function Activity(){
 const {isEs}=useI18n();
 const [rows,setRows]=useState<Entry[]>([]);
 const [limit,show]=useState(0);
 const [failed,error]=useState(false);
 const p=useProgress();
 useEffect(()=>{
   let alive=true;
   if(limit&&!p)void history().then(items=>{if(alive){setRows(items);error(false)}}).catch(()=>{if(alive)error(true)});
   return ()=>{alive=false};
 },[!!limit,p]);
 return <PanelSection>
 <PanelSectionRow><DialogButton onClick={()=>show(limit?0:20)}>{limit?(isEs?"Cerrar historial":"Close history"):(isEs?"Actividad reciente":"Recent activity")}</DialogButton></PanelSectionRow>
 {limit>0&&<>
 {!rows.length&&<PanelSectionRow>{failed?"Error":isEs?"Sin actividad":"No activity"}</PanelSectionRow>}
 {rows.slice(0,limit).map((r,i)=><PanelSectionRow key={i}><Focusable className="ss-card" style={{fontSize:12,overflowWrap:"anywhere"}}>
 <strong>{r.name}</strong><div>{label(r.result)} · {r.automatic?"Auto":"Manual"}</div>
 <div>{new Date(r.at).toLocaleString()} · {r.device}</div>
 <div>{formatBytes(r.bytes)} · {(r.duration_ms/1000).toFixed(1)} s</div>
 </Focusable></PanelSectionRow>)}
 {rows.length>limit&&<PanelSectionRow><DialogButton onClick={()=>show(limit+20)}>{isEs?"Ver más":"Show more"}</DialogButton></PanelSectionRow>}
 </>}
 </PanelSection>;
}
