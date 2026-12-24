import { SQL } from "bun";
import { readFileSync } from "node:fs";

const root = "packages/storage/src/";
const read = (path: string) => readFileSync(root + path + ".rs", "utf8");
const literal = (source: string, pattern: RegExp) => {
  const match = source.match(pattern);
  if (!match) throw new Error("SQL fixture no longer matches the source");
  return match[1];
};
const stringAfter = (source: string, marker: string) => {
  const offset = source.indexOf(marker);
  if (offset < 0) throw new Error("SQL marker no longer matches the source");
  return literal(source.slice(offset), /"([^"]+)"/);
};
const constant = (source: string, name: string) =>
  literal(source, new RegExp(name + ': &str =\\s*"([^"]+)"'));
const quote = (value: unknown) =>
  value == null ? "NULL" : "'" + String(value).replaceAll("'", "''") + "'";

const ledger = read("ledger");
const recovery = read("ledger/recovery");
const enrolled = read("ledger/enrolled_seats");
const direct = read("ledger/messages/direct");
const notices = read("ledger/message_notices");
const sent = read("ledger/messages/sent");
const announcement = read("ledger/messages/announcements");
const prefix = stringAfter(ledger, "macro_rules! select_discovery_histories");
const discovery = (name: string) =>
  prefix + stringAfter(ledger, name + ": &str = select_discovery_histories!(")
  + " ORDER BY run_id, sequence";

const bindingMacro = enrolled.split("macro_rules! binding_candidates_sql")[1]
  .split("macro_rules! sqlite_binding_candidates")[0];
const bindingPieces = [...bindingMacro.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
const pgBinding = enrolled.split("macro_rules! postgres_binding_candidates")[1]
  .split("macro_rules! binding_history_query")[0];
const bindingExpressions = [...pgBinding.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
const bindingPrefix = bindingPieces.map((part, index) =>
  part + (bindingExpressions[index] ?? "")).join("");
const legacyActive = enrolled.split("macro_rules! histories_sql")[1].split("pub(super) async")[0];
const legacyPieces = [...legacyActive.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
const legacyExpressions = [...enrolled.matchAll(/"([^"]+)"/g)].map((match) => match[1])
  .filter((piece) => piece.includes("json_array_elements") || piece.startsWith("CAST(seat.transition")).slice(0, 3);
const legacyQuery = legacyPieces.map((part, index) =>
  part + (legacyExpressions[index] ?? "")).join("");

const announcementParts = announcement.split("macro_rules! candidates_sql")[1].split("let limit")[0];
const announcementQuery = [...announcementParts.matchAll(/"([^"]+)"/g)].map((match) => match[1])
  .join(stringAfter(announcement, "Postgres(conn) => sqlx::query_scalar(candidates_sql!("));

const legacyWaiting = (alias: string) => literal(notices, /"(\{delivery\}\.state = 'waiting'[\s\S]+?)"\s*\)/)
  .replaceAll("{delivery}", alias).replaceAll("{event_id}", 'event_id COLLATE "C"');
const waiting = stringAfter(direct, "format!(\n                \"SELECT d.delivery_id")
  .replaceAll("{original}", stringAfter(direct, "let original = if postgres"))
  .replaceAll("{target}", "(m.intent::jsonb)")
  .replaceAll("{direct_waiting}", legacyWaiting("original"))
  .replaceAll("{retention_ms}", "2592000000")
  .replaceAll("{notice_deadline_ms}", "300000")
  .replaceAll("{CLOSING_NOTICE_COMMAND_PREFIX}", constant(direct, "CLOSING_NOTICE_COMMAND_PREFIX"));
const evidence = stringAfter(sent, 'format!(\n        "LEFT JOIN')
  .replaceAll("{legacy_receipt}", constant(sent, "POSTGRES_LEGACY_RECEIPT"));
const sentQuery = (undelivered: boolean) => {
  const candidates = undelivered
    ? stringAfter(sent, 'format!(\n            "{waiting}')
      .replace("{waiting}", constant(sent, "WAITING"))
      .replace("{notice_lookup}", constant(sent, "LEGACY_NOTICE_LOOKUP"))
    : constant(sent, "RECENT");
  const selection = undelivered
    ? stringAfter(sent, "let selection = if undelivered")
    : stringAfter(sent, "} else {\n        \"SELECT classified.*");
  return stringAfter(sent, 'format!(\n        "WITH candidate')
    .replaceAll("{candidates}", candidates)
    .replaceAll("{direct_waiting}", legacyWaiting("d"))
    .replaceAll("{LEGACY_INPUT_ADMITTED}", constant(sent, "LEGACY_INPUT_ADMITTED"))
    .replaceAll("{lookup}", undelivered ? constant(sent, "POSTGRES_LOOKUP") : "azami_messages m")
    .replaceAll("{legacy_evidence}", evidence)
    .replaceAll("{compact_events}", constant(sent, "POSTGRES_COMPACT_EVENTS")
      .replaceAll("{COMPACT_EVENT_FILTER}", constant(sent, "COMPACT_EVENT_FILTER")))
    .replaceAll("{selection}", selection)
    .replaceAll("{LEGACY_EXPIRED_WAITING}", constant(notices, "LEGACY_EXPIRED_WAITING").replaceAll("'", "''"));
};

const url = Bun.env.AZAMI_REOFFER_RESTORED;
if (!url || new URL(url).hostname !== "127.0.0.1" || new URL(url).pathname !== "/measure_restored")
  throw new Error("Disposable loopback restoration required");
const db = new SQL(url, { max: 1, prepare: false });
let stage = "analyze";
try {
  await db.unsafe("BEGIN READ WRITE");
  await db.unsafe("ANALYZE");
  await db.unsafe("COMMIT");
  const [clock] = await db.unsafe("SELECT MAX(occurred_at) AS t, COUNT(*) AS events FROM azami_ledger_events");
  const [seat] = await db.unsafe(`SELECT node_id, team_id, pane_id, session_id, window_id, member_id
    FROM azami_delivery_seats ORDER BY team_id, member_id LIMIT 1`);
  const [speaker] = await db.unsafe(`SELECT source_team, source_member, accepted_ms
    FROM azami_messages WHERE source_operator IS NULL AND source_member IS NOT NULL
    ORDER BY accepted_ms DESC LIMIT 1`);
  const [target] = await db.unsafe(`SELECT d.delivery_id, s.node_id, s.window_id, s.session_id,
      d.member_id, d.team_id, d.kind, d.state
    FROM azami_direct_deliveries d JOIN azami_delivery_seats s USING (team_id, member_id)
    ORDER BY (d.state = 'waiting') DESC, d.delivery_id LIMIT 1`);
  const [teamOwner] = await db.unsafe(`SELECT operator_id FROM azami_active_team_names
    WHERE operator_id IS NOT NULL ORDER BY run_id LIMIT 1`);
  const now = Number(speaker?.accepted_ms ?? clock.t);
  const cutoff = now - 2592000000;
  const [node, team, pane, session, window] =
    [seat.node_id, seat.team_id, seat.pane_id, seat.session_id, seat.window_id, seat.member_id].map(quote);
  const [delivery, targetNode, targetWindow, targetSession, targetMember, targetTeam] =
    [target?.delivery_id, target?.node_id, target?.window_id, target?.session_id,
      target?.member_id, target?.team_id].map(quote);
  const sentTeam = quote(speaker?.source_team ?? seat.team_id);
  const sentMember = quote(speaker?.source_member ?? seat.member_id);
  const legacyPrefix = "message-notice-offer:" + (target?.delivery_id ?? "");
  const missingThread = quote(constant(direct, "CODEX_THREAD_MISSING"));
  const prefixSkip = constant(direct, "NON_DELIVERY_PREFIX").length + 1;
  const cases: Array<[string, string, string, unknown[]]> = [
    ["explicit_team", discovery("READ_DISCOVERY_HISTORIES"), "text,text,bool", [team, "NULL", true]],
    ["active_directory", discovery("READ_ACTIVE_DIRECTORY_HISTORIES"), "", []],
    ["enrolled_directory", discovery("READ_ENROLLED_DIRECTORY_HISTORIES"), "text", [node]],
    ["legacy_active_seats", legacyQuery, "text", [quote(JSON.stringify([[seat.node_id, seat.pane_id]]))]],
    ["binding_histories", bindingPrefix + stringAfter(enrolled, "macro_rules! binding_history_query"),
      "text,text,bool", [node, pane, false]],
    ["binding_candidates", bindingPrefix + stringAfter(enrolled, "sqlx::query_as($backend!("),
      "text,text", [node, pane]],
    ["earlier_window_task", stringAfter(recovery, 'const SQL: &str = "SELECT gate.active'),
      "text,text,text,text,text,bool,text,bigint,bool,text",
      [node, team, window, pane, session, true, "'delivery_registered'", 1, true, "'delivery_fenced_offer_reserved'"]],
    ["deferred_page", stringAfter(recovery, 'const SQL: &str = "SELECT sequence, run_id, event_id'),
      "text,bigint", [node, 0]],
    ["cancellation_page", stringAfter(read("ledger/cancellation"), 'const SQL: &str = "SELECT sequence, run_id, event_id'),
      "text,bigint", [node, 0]],
    ["announcement", announcementQuery, "text,bigint", [quote(teamOwner?.operator_id), 65]],
    ["direct_waiting", waiting, "text,text,bigint,text,bigint,int,text,text", [
      node, "NULL", now, "NULL", cutoff, prefixSkip, missingThread, quote(constant(direct, "CODEX_HOLD_EXPIRED")),
    ]],
    ["direct_claim", stringAfter(direct, '"UPDATE azami_direct_deliveries\n                     SET offer_route'),
      "text,text,text,bigint,text,text,bigint,text,text,bool,text,int,bigint,bool,text", [
        delivery, targetNode, targetWindow, now, quote(legacyPrefix + ":"), quote(legacyPrefix + ";"),
        cutoff, targetMember, targetSession, false, missingThread, prefixSkip, cutoff - 2592000000, false, "NULL",
      ]],
    ["moved_window", stringAfter(direct, '"UPDATE azami_direct_deliveries AS d\n             SET outcome_ms'),
      "text,bigint,text,text,text,text,text,bool", [
        targetTeam, now, quote(constant(direct, "MOVED_SEAT_REASON")), quote(constant(direct, "NON_DELIVERY_PREFIX")),
        targetMember, targetWindow, missingThread, false,
      ]],
    ["sent_recent", sentQuery(false), "text,text,bigint", [sentTeam, sentMember, now]],
    ["sent_undelivered", sentQuery(true), "text,text,bigint", [sentTeam, sentMember, now]],
  ];
  console.log("events\t" + clock.events + "\tclaim_sample_state\t" + (target?.state ?? "absent"));
  console.log("query\tmode\tplan_ms\texecution_ms\trows\tshared_hit\tshared_read");
  const start = Bun.env.AZAMI_RELATED_PLAN_START;
  const index = start ? cases.findIndex(([name]) => name === start) : 0;
  if (index < 0) throw new Error("Unknown first query");
  for (const [name, sql, types, values] of cases.slice(index)) {
    for (const mode of ["force_custom_plan", "force_generic_plan"]) {
      stage = name + "/" + mode;
      await db.unsafe("BEGIN READ WRITE");
      try {
        await db.unsafe("SET LOCAL plan_cache_mode = " + mode);
        await db.unsafe("SET LOCAL statement_timeout = '2s'");
        await db.unsafe(`PREPARE measured ${types ? "(" + types + ")" : ""} AS ${sql}`);
        const [row] = await db.unsafe(`EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) EXECUTE measured${types ? "(" + values.join(",") + ")" : ""}`);
        const raw = row["QUERY PLAN"];
        const [plan] = typeof raw === "string" ? JSON.parse(raw) : raw;
        console.log([name, types ? mode : "no_parameters/" + mode, plan["Planning Time"],
          plan["Execution Time"], plan.Plan["Actual Rows"], plan.Plan["Shared Hit Blocks"] ?? 0,
          plan.Plan["Shared Read Blocks"] ?? 0].join("\t"));
      } finally {
        await db.unsafe("ROLLBACK");
        await db.unsafe("DEALLOCATE ALL");
      }
    }
  }
} catch (error) {
  // The PostgreSQL error may quote identifiers or parameter values.
  console.error(stage + ": " + (error?.errno ?? error?.code ?? "fixture_error"));
  process.exitCode = 1;
} finally {
  await db.close();
}
