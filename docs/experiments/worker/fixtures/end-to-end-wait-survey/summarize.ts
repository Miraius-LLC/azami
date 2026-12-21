import {readFileSync} from "node:fs";
const root = process.argv[2];
const raw=readFileSync(root+"/samples.jsonl","utf8").trim().split("\n").map(l=>JSON.parse(l));
const rows = raw.filter(r=>r.sample>0);
function stats(label, values){
  const v=values.filter(Number.isFinite).sort((a,b)=>a-b), n=v.length;
  if(!n){console.log(label,'n=0');return}
  const q=p=>v[Math.max(0,Math.ceil(p*n)-1)];
  const med=n%2===0?(v[n/2-1]+v[n/2])/2:v[(n-1)/2];
  console.log(label, JSON.stringify({n,min:v[0],med,p95:q(.95),p99:q(.99),max:v.at(-1),values:v}));
}
const stage=(r,k)=>r.events.find(e=>e[0]===k)?.[1];
for (const kind of ['first-task','warm-task','message']) {
  const selected=rows.filter(r=>r.kind===kind);
  stats(kind,selected.map(r=>r.handed-r.start));
  stats(kind+' CLI',selected.map(r=>r.returned-r.start));
  const record=kind==='message'?'RecordMessage':'IssueTask';
  stats(kind+' call→record',selected.map(r=>stage(r,record)-r.start));
  stats(kind+' record→reserve',selected.map(r=>stage(r,'ReserveFencedDeliveryOffer')-stage(r,record)));
  stats(kind+' reserve→bind',selected.map(r=>stage(r,'BindDeliverySession')-stage(r,'ReserveFencedDeliveryOffer')));
  stats(kind+' bind→admit',selected.map(r=>stage(r,'AdmitDeliveryInput')-stage(r,'BindDeliverySession')));
  stats(kind+' admit→provider',selected.map(r=>r.handed-stage(r,'AdmitDeliveryInput')));
  stats(kind+' reserve→provider',selected.map(r=>r.handed-stage(r,'ReserveFencedDeliveryOffer')));
}
for(const event of [true,false]){
  const selected=rows.filter(r=>r.kind==='first-task'&&r.event===event);
  stats('open→snapshot '+event,selected.map(r=>r.snapshot-r.open));
  stats('snapshot→observed '+event,selected.map(r=>r.observed-r.snapshot));
  stats('open→observed '+event,selected.map(r=>r.observed-r.open));
  stats('open→first-task '+event,selected.map(r=>r.handed-r.open));
}
stats('seating',rows.filter(r=>r.kind==='first-task').map(r=>r.seated-r.seat_start));
const restarts=rows.filter(r=>r.kind==='return');
stats('server restart→observations',restarts.map(r=>r.rejoined-r.restart));
stats('server launch→ready (includes stopping)',restarts.map(r=>r.ready-r.restart));
stats('same Worker after ready',restarts.map(r=>r.rejoined-r.ready));
stats('worker stop→fresh observation',restarts.map(r=>r.replaced-r.replace));
stats('worker new child→fresh observation',restarts.map(r=>r.replaced-r.stopped));
const stages=readFileSync(root+"/managed-samples.jsonl","utf8").trim().split("\n").map(l=>JSON.parse(l));
const completed=stages.filter(r=>r.sample>0&&r.success);
stats('managed old ready→replacement snapshot',completed.map(r=>r.snapshot_pending-r.old_ready));
stats('managed replacement snapshot→active',completed.map(r=>r.active-r.snapshot_pending));
stats('managed old ready→active',completed.map(r=>r.active-r.old_ready));

const recovery=readFileSync(root+"/reconnect-samples.jsonl","utf8").trim().split("\n").map(l=>JSON.parse(l)).filter(r=>r.sample>0);
stats("reconnect selected backoff",recovery.map(r=>r.backoff));
stats("retry start→connection recovered",recovery.map(r=>r.recovered-r.attempt));
