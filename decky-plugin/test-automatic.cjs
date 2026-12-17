// Exercise the production event handlers with a deterministic Steam clock.
const ts=require("typescript"),fs=require("fs"),vm=require("vm"),assert=require("node:assert/strict");
const src=ts.transpileModule(fs.readFileSync(__dirname+"/src/automatic.tsx","utf8"),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.React}}).outputText;
let poll,notify,next=0, transfers=0;
const timers=new Map(), Router={MainRunningApp:null};
const game={game_id:"steam_42",steam_app_id:42,save_path:"test",name:"demo",planned_direction:"upload"};
const prefs={enabled:true,exit:true,startup:false,excluded:[]};
const api={
 auto_settings:async()=>prefs,game_active:async()=>true,background_games:async()=>[game],
 automatic_game:async()=>{transfers++;return {game_id:game.game_id,replaced:true,direction:"upload"}}
};
const window={SteamClient:{GameSessions:{RegisterForAppLifetimeNotifications(cb){notify=(bRunning)=>cb({unAppID:42,bRunning});return {unregister(){}}}}},
 setInterval(fn){poll=fn;return 1},clearInterval(){poll=null},setTimeout(fn){timers.set(++next,fn);return next},clearTimeout(id){timers.delete(id)},dispatchEvent(){}};
const exportsObject={};
vm.runInNewContext(src,{window,console,CustomEvent:class{},Event:class{},exports:exportsObject,require:()=>({Router,callable:key=>api[key],subscribeProgress:()=>()=>{},beginBatch(){},endBatch(){},getStatus:async()=>({connected:true})})});
const settle=()=>new Promise(resolve=>setImmediate(resolve));
async function expire(){for(const [k,fn] of [...timers]){timers.delete(k);fn()}await settle();}
(async()=>{
 const stop=exportsObject.start();await settle();
 Router.MainRunningApp={appid:42};notify(true);poll();notify(false);
 await expire();assert.equal(transfers,0);
 Router.MainRunningApp=null;poll();await expire();assert.equal(transfers,1);
 Router.MainRunningApp={appid:42};poll();Router.MainRunningApp=null;poll();
 await expire();assert.equal(transfers,2);
 notify(true);notify(false);notify(false);await expire();assert.equal(transfers,3);
 notify(true);notify(false);notify(true);await expire();assert.equal(transfers,3);
 stop();assert.equal(poll,null);
 console.log("Steam late, missing, duplicate and rapid restart events OK");
})().catch(e=>{console.error(e);process.exitCode=1});
