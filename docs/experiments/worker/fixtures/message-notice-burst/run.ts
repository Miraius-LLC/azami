import {createConnection,createServer} from 'node:net';
import {existsSync,mkdtempSync, mkdirSync, readdirSync, readFileSync, statSync, rmSync, unlinkSync, writeFileSync} from 'node:fs';
import {createHash, randomBytes} from 'node:crypto';
import {tmpdir} from 'node:os';
const bin=process.argv[2], root=mkdtempSync('/tmp/az-hot-');
const sha=(x:string)=>createHash('sha256').update(x).digest('hex');
const token=randomBytes(24).toString('hex');
const clients=new Set<any>(), sockets=new Set<any>();
let holdNative=false;
const trace:string[]=[];
const threads=new Map<string,string>();
let threadSeq=0;
const stalled=new Set<any>();
const liveWorkers=new Map<string,any>();
const delay=(ms:number)=>Bun.sleep(ms);
function env(base:string,extra={}) {
 return {PATH:root+'/bin:/usr/bin:/bin',AZ_FIXTURE_MACHINE:base,AZ_FIXTURE_ROOT:root,HOME:base+'/home',XDG_CONFIG_HOME:base+'/config',XDG_DATA_HOME:base+'/data',XDG_RUNTIME_DIR:base+'/runtime',TMPDIR:root,LANG:'en_US.UTF-8',...extra}
}
async function run(base:string, args:string[], opts:any={}) {
 const p=Bun.spawn(opts.pty?['/usr/bin/script','-q','/dev/null',bin,'--lang','en',...args]:[bin,'--lang',opts.lang??'en',...(opts.json===false?[]:['--json']),...args],{cwd:root,env:env(base,{...(opts.operator?{AZAMI_TOKEN:token}:{}),...(opts.pane?{HERDR_PANE_ID:opts.pane,AZAMI_WORKER_PROVIDER_SOCKET:base+'/herdr.sock'}:{})}),stdin:opts.body===undefined?'ignore':new Blob([opts.body]),stdout:'pipe',stderr:'pipe'});
 clients.add(p);
 let timer=setTimeout(()=>p.kill(),16000);
 try {
 const [out,err,code]=await Promise.all([new Response(p.stdout).text(),new Response(p.stderr).text(),p.exited]);
 let j;
 try {j=JSON.parse(code===0?out:err)} catch {}
 return {code,out,err,j};
 } finally {clearTimeout(timer);clients.delete(p)}
}
function need(r:any, stage:string) {
 if(r.code!==0) throw Error(stage+' '+r.code+' '+(r.j?.code??r.err).slice(0,250));
 return r.j?.result ?? r.out
}
const open=async()=>{const p=Bun.listen({hostname:'127.0.0.1',port:0,socket:{data(){}}});const port=p.port;p.stop(true);return port};
const primary=root+'/a', secondary=root+'/b';
function dirs(b:string){for(const d of ['home','config/azami','data','runtime'])mkdirSync(b+'/'+d,{recursive:true,mode:0o700})}
const api=await open(), health=await open();
const proxy=createServer(front=>{
 const back=createConnection(api,'127.0.0.1');
 sockets.add(front);sockets.add(back);
 front.on('error',()=>back.destroy());back.on('error',()=>front.destroy());
 front.on('close',()=>{sockets.delete(front);back.destroy()});
 back.on('close',()=>{sockets.delete(back);front.destroy()});
 let seen='';
 front.on('data',d=>{
  seen+=d.toString('latin1');
  const paths=[...seen.matchAll(/POST (\/azami\.v1\.[A-Za-z]+Service\/[A-Za-z]+) HTTP\/1\.[01]\r\n/g)];
  if(paths.length){for(const path of paths)trace.push(path[1]);seen=seen.slice((paths.at(-1)?.index??0)+paths.at(-1)![0].length)}
  if(seen.length>512)seen=seen.slice(-512);
 });
 front.pipe(back);back.pipe(front);
});
await new Promise<void>(resolve=>proxy.listen(0,'127.0.0.1',resolve));
const origin='http://127.0.0.1:'+(proxy.address() as any).port;
for(const b of [primary,secondary]){dirs(b);writeFileSync(b+'/config/azami/config.toml','version = 1\nserver_url = "'+origin+'"\n');}
const serverToml=root+'/server.toml'; writeFileSync(serverToml,'listen = "127.0.0.1:'+api+'"\nhealth_port = '+health+'\ndatabase_url = "sqlite://'+root+'/fixture.db?mode=rwc"\nclient_token_sha256 = "'+sha(token)+'"\n',{mode:0o600});
mkdirSync(root+'/bin'); mkdirSync(root+'/mail');
writeFileSync(root+'/formation.toml','version = 1\nid = "fixture"\ncoordinator = "lead"\n[[roles]]\nid = "lead"\n[[roles]]\nid = "review"\n');
writeFileSync(root+'/bin/codex', [
  '#!/bin/sh',
  'set -eu',
  '[ "$1" = queue ] || exit 2',
  'if [ "$2" = --help ]; then',
  '  while [ -f "$AZ_FIXTURE_MACHINE/hold-probe" ]; do sleep 0.05; done',
  '  printf "%s\\n" "--thread --message"; exit 0',
  'fi',
  '[ "$2" = --thread ] || exit 2',
  'case "$4" in --message=*) ;; *) exit 2 ;; esac',
  'mail=$(mktemp "$AZ_FIXTURE_ROOT/mail/$3.XXXXXX")',
  'printf "%s\\n" "\${4#--message=}" >"$mail"',
].join('\n')+'\n',{mode:0o700});
function background(base:string,args:string[],name:string,extra={}) {
 const p=Bun.spawn([bin,'--lang','en',...args],{cwd:root,env:env(base,extra),stdin:'ignore',stdout:Bun.file(root+'/'+name+'.out'),stderr:Bun.file(root+'/'+name+'.err')});
 clients.add(p);return p;
}
async function server(){
 const p=background(primary,['server','start','--config',serverToml],'server');
 for(let i=0;i<160;i++){
  try { const r=await fetch('http://127.0.0.1:'+health+'/readyz',{signal:AbortSignal.timeout(250)});if(r.ok) return p; } catch {}
  if(p.exitCode!==null) break; await delay(50);
 }
 throw Error('disposable server readiness failed; '+root)
}
async function worker(base:string,names:string[]) {
 for(const name of names){threads.set(name,'00000000-0000-4000-8000-'+(++threadSeq).toString().padStart(12,'0'))}
 const fake=createServer(sock=>{
  sockets.add(sock); sock.on('close',()=>sockets.delete(sock));sock.on('error',()=>{});
  let pending='';
  sock.on('data',chunk=>{
   pending+=chunk.toString();for(let ix; (ix=pending.indexOf('\n'))!==-1;){
    let line=pending.slice(0,ix);pending=pending.slice(ix+1);if(!line)continue;
    const q=JSON.parse(line);const panes=names.map(n=>({pane_id:n,label:n,agent_status:'idle',agent_session:{kind:'id',source:'herdr:codex',agent:'codex',value:threads.get(n)}}));
    if(q.method==='pane.process_info' && base===secondary && holdNative){stalled.add(sock);sock.on('close',()=>stalled.delete(sock));continue}
    const result=q.method==='events.subscribe'?{type:'subscription_started'}:q.method==='session.snapshot'?{type:'session_snapshot',snapshot:{panes}}:null;
    if(result)sock.write(JSON.stringify({id:q.id,result})+'\n');else sock.end();
   }
  });
 });
 fakes.push(fake);
 await new Promise<void>((resolve,reject)=>{fake.once('error',reject);fake.listen(base+'/herdr.sock',resolve)});
 let terminalText='';
 const pairingCommand=Bun.spawn([bin,'--lang','en','worker','pairing',origin],{cwd:root,env:env(base),terminal:{data(_,bytes){terminalText+=Buffer.from(bytes).toString()}}});
 clients.add(pairingCommand);
 await delay(100); pairingCommand.terminal!.write(token+'\n');
 const pairingTimer=setTimeout(()=>pairingCommand.kill(),4000);
 const pairingExit=await pairingCommand.exited;clearTimeout(pairingTimer);pairingCommand.terminal!.close();clients.delete(pairingCommand);
 const p={out:terminalText,code:pairingExit};
 const pairing=p.out.replaceAll('\r','').match(/Pairing input:\n[ \t]*(\S+)/)?.[1];
 if(p.code!==0||!pairing) throw Error('pairing fixture failed: '+p.code+' header='+p.out.includes('Pairing input:')+' length='+p.out.length);
 need(await run(base,['worker','join',origin],{body:pairing+'\n'}),'join');
 const b=background(base,['worker','start'],'worker-'+names[0],{AZAMI_WORKER_PROVIDER_SOCKET:base+'/herdr.sock'});
 liveWorkers.set(base,b);
 for(let i=0;i<100;i++){
  const res=await run(base,['pane','list','--operator'],{operator:true});
  if(res.code===0 && names.every(n=>res.out.includes(n))) break;
  if(i===99||b.exitCode!==null)throw Error('worker panes did not appear at '+root);
  await delay(70)
 }
 return fake;
}
const actor=(base:string,pane:string,args:string[], opts:any={})=>run(base,args,{pane,...opts});
const log=(key:string,v:any)=>console.log(key,JSON.stringify(v));
const desc=(r:any)=>({exit:r.code,code:r.j?.code,next:r.j?.next_commands,message:r.j?.message});
let s, fakes:any[]=[];
try {

 s=await server();
 await worker(primary,['control']);
 await worker(secondary,['m1','m2','m3','m4']);

 const teamId='run:team-seed', members=['m1','m2','m3','m4'];
 writeFileSync(root+'/formation.toml',['version=1','id="fixture"','coordinator="control"','[[roles]]','id="control"',...members.flatMap(m=>['[[roles]]','id="'+m+'"'])].join('\n')+'\n');
 need(await actor(primary,'control',['team','create','fixture','--operator','--formation','formation.toml','--seat','control=control@control',...members.flatMap(m=>['--seat',m+'='+m+'@'+m]),'--command-id','team-seed'],{operator:true}),'team create');
 const A=(args:string[],o:any={})=>actor(primary,'control',args,o);
 const B=(pane:string,args:string[],o:any={})=>actor(secondary,pane,args,o);
 const down=(m:string,body:string)=>A(['message','write','member','--team',teamId,'--member',m],{body});
 const up=(m:string,body:string)=>B(m,['message','write','coordinator','--team',teamId],{body});
 const msgRead=(pane:string,id:string)=>pane==='control'?A(['message','read',id,'--team',teamId]):B(pane,['message','read',id,'--team',teamId]);
 const list=(pane:string)=>msgRead(pane,'');
 const lookup=(pane:string,command:string)=>pane==='control'?A(['message','write','--team',teamId,'--command-id',command]):B(pane,['message','write','--team',teamId,'--command-id',command]);
 const mailbox=(pane:string)=>readdirSync(root+'/mail').filter(file=>file.startsWith(threads.get(pane)+'.')).map(file=>readFileSync(root+'/mail/'+file,'utf8'));
 async function until<T>(f:()=>T|undefined|Promise<T|undefined>, label:string, timeout=11000){
  const stop=Date.now()+timeout;
  do{const result=await f();if(result!==undefined)return result; await delay(70)}while(Date.now()<stop);
  throw Error('Timeout during '+label)
 }
 const {Database}=await import('bun:sqlite');
 const db=new Database(root+'/fixture.db');db.exec('PRAGMA busy_timeout=6000');
 const query=db.query("SELECT event_type,occurred_at,transition FROM azami_ledger_events WHERE run_id=?1 AND (json_extract(transition,'$.delivery')=?2 OR json_extract(transition,'$.delivery_fenced_offer_reserved.delivery')=?2) ORDER BY sequence");
 const noticeState=db.query("SELECT n.state,n.deadline_ms,m.accepted_ms FROM azami_message_notices n JOIN azami_messages m USING(command_id) WHERE n.command_id=?");
 const reserves=(message:any)=>query.all(teamId,'delivery:'+message.message_id).filter((e:any)=>e.event_type==='delivery_fenced_offer_reserved');
 let failed=false;
 async function burst(direction:string,base:string, send:(m:string,b:string)=>Promise<any>){
  const hold=base+'/hold-probe';writeFileSync(hold,'hold');
  let receipts:any[]=[];
  let releasedAt=0;
  try{
    if(direction==='outbound'){
     for(const pane of members)receipts.push(need(await send(pane,'burst '+direction+' '+pane),'burst send '+direction));
    } else {
     receipts=(await Promise.all(members.map(pane=>send(pane,'burst '+direction+' '+pane)))).map(r=>need(r,'burst send '+direction))
    }
    await until(()=>receipts.every(r=>reserves(r).length>0)?true:undefined,'reserve every '+direction);
    await delay(160);
  }finally{releasedAt=Date.now();unlinkSync(hold)}

  const paneAt=(i:number)=>direction==="outbound"?members[i]:"control";
  const matchingFiles=(pane:string,id:string)=>readdirSync(root+"/mail").filter(file=>file.startsWith(threads.get(pane)+".")&&readFileSync(root+"/mail/"+file,"utf8").includes(id));
  try {
    await until(()=>receipts.every((m,i)=>matchingFiles(paneAt(i),m.message_id).length===1)?true:undefined,"all native handoffs "+direction,11000);
  } catch {
    failed=true;
  }
  await delay(1200);
  const record=receipts.map((m,i)=>{
    const files=matchingFiles(paneAt(i),m.message_id);
    const accepted=(noticeState.get(m.command_id) as any).accepted_ms;
    const delivered = files.length ? Math.round(statSync(root+"/mail/"+files[0]).mtimeMs) : null;
    const events = query.all(teamId,"delivery:"+m.message_id) as {event_type:string,occurred_at:number}[];
    return {count:files.length, accepted, delivered,
      reservations:reserves(m).map((event:any)=>event.occurred_at-accepted),
      retries:events.filter(e=>e.event_type==="message_notice_retry_scheduled").map(e=>e.occurred_at-accepted),
      admissions:events.filter(e=>e.event_type==="delivery_input_admitted").map(e=>e.occurred_at-accepted)};

  });
  if(record.some(x=>x.count!==1)) failed=true;
  const delivered = Math.max(...record.map(r=>r.delivered??0));
  const firstWrite = Math.min(...record.map(r=>r.accepted));
  log("burst "+direction,{spanMs:delivered?delivered-firstWrite:null,
    gateMs:releasedAt-firstWrite,afterGateMs:delivered?delivered-releasedAt:null,
    notices:record.map(({accepted,delivered,...m})=>({...m,
      queueMs:delivered===null?null:delivered-accepted}))});

  return record;
 }
 const outward=await burst('outbound',secondary,down);
 const inward=await burst('inbound',primary,up);
 if(failed) throw Error("each burst notice must enter its native queue exactly once");
 db.close();
} catch(e) {console.error(String(e));process.exitCode=1}
finally {
 for (const sock of sockets)sock.destroy();
 proxy.close();
 for (const fake of fakes)fake.close();
 for (const child of clients)if(child.exitCode===null)child.kill('SIGTERM');
 await Promise.race([Promise.allSettled([...clients].map(p=>p.exited)),delay(2000)]);
 for (const child of clients)if(child.exitCode===null)child.kill('SIGKILL');
 await Promise.allSettled([...clients].map(child=>child.exited));
 rmSync(root,{recursive:true,force:true});
}
