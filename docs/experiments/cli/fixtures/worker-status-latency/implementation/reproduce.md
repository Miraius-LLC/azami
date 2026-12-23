# Reproduce the paired Worker status comparison

Use the two release binaries described in the
[record](../../../worker/worker-status-latency.md#implementation-results).
Copy them into one working directory as `baseline` and `candidate`.
With an installed and loaded Worker on macOS, check that the saved
registration has an endpoint, adapter approval is disabled, and no
adapter transition is pending. Keep the same service for the entire run.
Set `TRIAL_DIR` to the working directory containing the binaries.

```sh
run-heavy-check -- bun -e '
const {loadavg}=await import("node:os");
const dir=process.argv.at(-1);
const args=["--lang","en","worker","status","--json"];
const rows=["round\torder\tarm\texit\tms\tload1\tprovider\tendpoint_hidden"];
const pairs=["round\tworker_same\tnon_adapter_output_matches"];
const marker=Bun.file(process.env.HOME+"/Library/Application Support/azami/org.azami.worker/adapter-update.json");
const rest=(value)=>{
  delete value.provider_availability;
  delete value.plan?.provider_socket;
  delete value.plan?.provider_source;
  delete value.plan?.environment?.AZAMI_WORKER_PROVIDER_SOCKET;
  delete value.plan?.environment?.AZAMI_MANAGED_WORKER_ADAPTER_DISABLED;
  delete value.managed?.adapter;
  return JSON.stringify(value);
};
let pid;
for(let i=0;i<=20;i++){
  if(await marker.exists()) throw Error("adapter transition in progress");
  const order=i%2?["b","a2","a1"]:["a1","a2","b"];
  const values={};
  const load=loadavg()[0].toFixed(2);
  for(const [index,arm] of order.entries()){
    const start=performance.now();
    const p=Bun.spawnSync([dir+"/"+(arm==="b"?"candidate":"baseline"),...args],{stdin:"ignore",stdout:"pipe",stderr:"pipe"});
    const ms=(performance.now()-start).toFixed(3);
    const status=p.exitCode===0?JSON.parse(p.stdout.toString()).result:null;
    const hidden=status&&!("provider_availability" in status)&&!status.plan?.provider_socket&&!status.plan?.provider_source&&!status.managed?.adapter&&!status.plan?.environment?.AZAMI_WORKER_PROVIDER_SOCKET;
    rows.push([i,index,arm,p.exitCode,ms,load,status?.provider_availability??"omitted",!!hidden].join("\t"));
    values[arm]={status,hidden};
  }
  pid??=values.a1.status?.pid;
  const stable=typeof pid==="number"&&Object.values(values).every(({status})=>status?.pid===pid&&status.loaded&&status.managed?.delivery_ready);
  const comparable=Object.values(values).every(({status})=>!!status)&&rest(values.a1.status)===rest(values.a2.status)&&rest(values.a1.status)===rest(values.b.status);
  pairs.push([i,stable,comparable].join("\t"));
  await Bun.write(dir+"/paired-wall.tsv",rows.join("\n")+"\n");
  await Bun.write(dir+"/paired-output.tsv",pairs.join("\n")+"\n");
  if(!stable||!comparable||!values.b.hidden) throw Error("fixture or expected status changed");
}
' "$TRIAL_DIR"
```
