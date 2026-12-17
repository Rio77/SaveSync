import React, {useState,useEffect} from "react";
import {ModalRoot,DialogHeader,DialogBody,DialogButton,TextField,Focusable} from "@decky/ui";
import {openFilePicker,FileSelectionType} from "@decky/api";
import {gridKey,coverOptions,chooseCover,loadLocalCovers} from "../api";
import {useI18n} from "../i18n";

export function CoverPicker({id,name,save,closeModal}:{id:string;name:string;save:(image:string)=>Promise<void>;closeModal?:()=>void}){
 const {isEs,T}=useI18n();
 const [key,setKey]=useState("");
 const [editing,setEditing]=useState(false);
 const [query,setQuery]=useState(name);
 const [results,setResults]=useState<Array<[string,string]>>([]);
 const [busy,setBusy]=useState(false);
 const [error,setError]=useState("");
 async function search(){
  if(!query.trim()) return;
  setBusy(true);setResults([]);setError("");
  try{
   const paths=await coverOptions(query);
   let count=0;
   for(const path of paths){
    const map=await loadLocalCovers([{game_id:id,cover_path:path}]);
    if(map[id]){count++;setResults(prev=>[...prev,[path,map[id]]]);}
   }
   if(!count)setError(T.toastCoverMissing);
  }catch(e){setError(String(e));}finally{setBusy(false);}
 }
 useEffect(()=>{if(!name.startsWith("Eden · "))void search();},[]);
 async function apply(file?:string){
  try{
   if(!file){const result=await openFilePicker(FileSelectionType.FILE,"/home/deck",false,true);file=result.realpath||result.path;}
   if(!file)return;
   const image=await chooseCover(id,file);
   if(!image)throw Error(T.toastCoverMissing);
   await save(image);closeModal?.();
  }catch(e){setError(String(e));}
 }
 return <ModalRoot closeModal={closeModal} onCancel={closeModal}>
  <DialogHeader>{T.refreshCoverBtn}</DialogHeader>
  <DialogBody>
   <DialogButton onClick={()=>setEditing(!editing)}>SteamGridDB · {isEs?"Clave personal":"API key"}</DialogButton>
   {editing&&<>
    <TextField bIsPassword value={key} onChange={e=>setKey(e.target.value)}/>
    <DialogButton disabled={busy} onClick={async()=>{try{await gridKey(key.trim());setKey("");setEditing(false);await search()}catch(e){setError(String(e))}}}>{key.trim()?(isEs?"Guardar":"Save"):(isEs?"Quitar clave":"Remove key")}</DialogButton>
   </>}
   <TextField value={query} onChange={e=>setQuery(e.target.value)} />
   <DialogButton disabled={busy} onClick={()=>void search()}>{busy?T.loading:T.refreshCoversBtn}</DialogButton>
   <DialogButton onClick={()=>void apply()}>{isEs?"Imagen local":"Local image"} · PNG, JPEG, WebP · 4 MiB</DialogButton>
   {error}
   <Focusable style={{display:"flex",flexWrap:"wrap",gap:8,maxHeight:310,overflowY:"auto"}}>
    {results.map(([path,url])=><DialogButton key={path} style={{width:125,minWidth:125,padding:4}} onClick={()=>void apply(path)}><img src={url} width={110} height={165} style={{objectFit:"contain"}} /></DialogButton>)}
   </Focusable>
  </DialogBody>
 </ModalRoot>;
}
