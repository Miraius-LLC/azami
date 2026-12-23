# Worker status follow-up probes

Use the same worktree and detailed release build as in
[the experiment record](../../worker/worker-status-latency.md). One round takes
the normal timed status, then calls the two service-manager reads with
stdout consumed in memory, then requests a single `session.snapshot` from
the same provider endpoint. Successful matching replies retain Boolean
comparisons and generic status strings. No provider output, manager
environment, credentials, PIDs or socket path are written.

```sh
out=$(mktemp -d /var/tmp/azami-worker-status-followup.XXXXXX)
run-heavy-check -- bun -e '
const [out,trace]=process.argv.slice(-2);
const {createConnection}=await import("node:net");
const {loadavg}=await import("node:os");
const {lstatSync}=await import("node:fs");
const cli=Bun.which("azami");
const uid=process.getuid();
const args=["--lang","en","worker","status","--json"];
const marker=Bun.file(process.env.HOME+"/Library/Application Support/azami/org.azami.worker/adapter-update.json");
const samples=["index\tprobe\tstatus\tns"];
const facts=["index\tload1\tworker_same\tworker_ready\tadapter_endpoint_matches\tadapter_health_fields\tchild_build_fields\tmanager_pid_matches\tjob_has_explicit_disabled_field\tmanager_enabled_matches\tprovider_answers\tprovider_availability_matches\tselected_and_delivery_build_match"];
const phases=["index\tphase\tns"];
let firstPid;
const stamp=()=>process.hrtime.bigint();
const timed=(i,key,duration,status)=>samples.push([i,key,status,duration].join("\t"));
function child(program,args,env){
 const t=stamp();
 const output=Bun.spawnSync([program,...args],{env,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
 return [output,stamp()-t];
}
function snapshot(path){
 return new Promise(resolve=>{
   const started=stamp(); let done=false; let data=Buffer.alloc(0);
   const socket=createConnection(path,()=>socket.write(JSON.stringify({id:"status-probe",method:"session.snapshot",params:{}})+"\n"));
   function finish(state){if(done)return;done=true;socket.destroy();resolve([state,stamp()-started]);}
   socket.setTimeout(2000,()=>finish("timeout"));
   socket.on("error",()=>finish("unavailable")); socket.on("end",()=>finish("closed"));
   socket.on("data",part=>{
     data=Buffer.concat([data,part]);
     if(data.length>1024*1024){finish("oversize");return;}
     const end=data.indexOf(10);
     if(end<0)return;
     try{
       const frame=JSON.parse(data.subarray(0,end));
       const valid=frame.id==="status-probe"&&frame.result?.type==="session_snapshot"&&Array.isArray(frame.result.snapshot?.panes);
       finish(valid?"available":"unexpected");
     }catch{finish("unexpected");}
   });
 });
}
const readTopLevel=(text,key)=>{
 let depth=0;
 for(const raw of text.split("\n")){
   const line=raw.trim();
   if(line==="}")depth--;
   if(depth===1&&line.startsWith(key+" = "))return line.slice(key.length+3);
   if(line.endsWith(" = {")||line.endsWith(" => {"))depth++;
 }
 return null;
};
const env={...process.env,AZAMI_STATUS_TIMINGS:"1"};
for(let i=0;i<=20;i++){
 if(await marker.exists())throw Error("adapter transition in progress");
 const [p,elapsed]=child(trace,args,env);
 timed(i,"status",elapsed,p.exitCode);
 if(p.exitCode!==0)throw Error("status refused");
 for(const m of p.stderr.toString().matchAll(/^azami-status-phase ([a-z_]+) (\d+)$/gm))phases.push([i,m[1],m[2]].join("\t"));
 const json=JSON.parse(p.stdout);
 const view=json.result??json; const managed=view.managed;
 const path=view.plan?.provider_socket;
 if(typeof path!=="string"||!lstatSync(path).isSocket())throw Error("provider endpoint is not a socket");
 if(i===0)firstPid=view.pid;
 const domain="gui/"+uid; const label="org.azami.worker";
 const [job,jobNs]=child("/bin/launchctl",["print",domain+"/"+label],process.env);
 const [disabled,disabledNs]=child("/bin/launchctl",["print-disabled",domain],process.env);
 timed(i,"launchctl_print_direct",jobNs,job.exitCode);
 timed(i,"launchctl_print_disabled_direct",disabledNs,disabled.exitCode);
 timed(i,"launchctl_direct_total",jobNs+disabledNs,job.exitCode===0?disabled.exitCode:job.exitCode);
 const [responding,providerNs]=await snapshot(path);
 timed(i,"session_snapshot_direct",providerNs,responding);
 const override=disabled.stdout.toString().split("\n").map(l=>l.trim()).find(l=>l.startsWith('"'+label+'" => '))?.split(" => ")[1]?.trim();
 const actual=override==="true"||override==="disabled"?false:override===undefined||override==="false"||override==="enabled"?true:null;
 const keys=Object.keys(managed?.adapter??{});
 facts.push([i,loadavg()[0].toFixed(2),typeof firstPid==="number"&&view.pid===firstPid,managed?.delivery_ready===true,managed?.adapter?.endpoint===path,keys.some(k=>/observation|available|success|timestamp/.test(k)),
    Object.keys(managed??{}).some(k=>/build|version/.test(k)),
    Number(readTopLevel(job.stdout.toString(),"pid"))===view.pid,readTopLevel(job.stdout.toString(),"disabled")!==null,
    disabled.exitCode===0&&actual===view.enabled,responding,responding===view.provider_availability,view.selected_build===view.delivery_build].join("\t"));
}
await Promise.all([Bun.write(out+"/followup-wall.tsv",samples.join("\n")+"\n"),Bun.write(out+"/followup-facts.tsv",facts.join("\n")+"\n"),Bun.write(out+"/followup-phases.tsv",phases.join("\n")+"\n")]);
' "$out" "$PWD/target/release/azami"
```

Use index 0 for the first observation and indices 1–20 for warm
statistics. Phases are nested. Sum the two launchctl wrapper spans within
each CLI index first. The direct subprocess total already combines
both subprocess durations for the same index. The read-only probes do
not apply a new provider, version or manager policy.

## Isolated correctness fixtures

The first test installs a disposable LaunchAgent for a synthetic
executable under a test label. The other two use disposable observation
fixtures. The regular Worker and provider are unaffected.

```sh
run-heavy-check -- cargo nextest run --locked \
  -p azami -p azami-plugin-herdr -p azami-worker --lib --bins \
  --run-ignored all -E 'test(disposable_launchd_lifecycle_and_binary_replacement) | test(reconnects_to_a_recreated_socket_and_discards_the_invalidated_snapshot) | test(preserves_native_window_across_plugin_start_and_stop)'
```

The recorded run passed all three selected tests, with 558 filtered out,
exit 0. Cargo issued an unused-dependency warning for the existing
`rcgen` dev dependency with this restricted target selection.
