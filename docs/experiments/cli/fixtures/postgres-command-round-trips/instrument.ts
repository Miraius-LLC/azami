// Run only in a disposable checkout. The measured fixture never ships as product code.
import { readFileSync, writeFileSync } from "node:fs";
const fixture = new URL("./", import.meta.url);
const read = (name: string) => readFileSync(new URL(name, fixture), "utf8");
function replace(path: string, marker: string, replacement: string) {
  const src = readFileSync(path, "utf8");
  if (src.split(marker).length !== 2) throw Error(`Expected one marker in ${path}: ${marker}`);
  writeFileSync(path, src.replace(marker, () => replacement));
}
const smoke = "apps/azami/tests/cli_smoke.rs";
const test = '    #[cfg(unix)]\n    #[test]\n    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]\n    fn postgres_member_cli_round_trip_budget() {';
replace(smoke, test, read("test.rs") + "\n" + test);
replace(smoke, '        let run = "run:member-cli";\n        if addition == Addition::Messages {',
  '        let run = "run:member-cli";\n' + read("scenario.rs") + '\n        if addition == Addition::Messages {');
const client = "packages/client/src/lib.rs";
const connector = read("../../../storage/fixtures/live-read-latency/connector.rs");
replace(client, "#[derive(Clone)]\nstruct OriginTransport {",
  connector + "\n#[derive(Clone)]\nstruct OriginTransport {");
replace(client, "HyperClient<HttpsConnector<HttpConnector>, ClientBody>",
  "HyperClient<MeasuredConnector<HttpsConnector<HttpConnector>>, ClientBody>");
replace(client, "http: builder.build(connector),", "http: builder.build(MeasuredConnector(connector)),");
replace(client, "        let pending_response = self.http.request(request);",
  '        if std::env::var_os("AZAMI_READ_PROBE").is_some() {\n            eprintln!("CENSUS_RPC {}", request.uri().path());\n        }\n        let pending_response = self.http.request(request);');
replace("packages/client/Cargo.toml", 'tokio = { workspace = true, features = ["sync"] }',
  'tokio = { workspace = true, features = ["sync"] }\ntower-service = "0.3"');
const lock = readFileSync("Cargo.lock", "utf8");
const stanza = lock.match(/name = "azami-client"[\s\S]*?(?=\[\[package\]\])/)?.[0];
if (!stanza) throw Error("Missing Client lock entry");
replace("Cargo.lock", stanza, stanza.replace(' "tokio",\n', ' "tokio",\n "tower-service",\n'));

if (process.env.AZAMI_CENSUS_DRIVER) {
  const server = "apps/server/src/lib.rs";
  replace(client, '            eprintln!("CENSUS_RPC {}", request.uri().path());',
    '            eprintln!("CENSUS_RPC {}", request.uri().path());\n' +
    '            let label = std::env::var("AZAMI_READ_PROBE").unwrap();\n' +
    '            request.headers_mut().insert("x-azami-census", label.parse().unwrap());');
  replace(client, '        if std::env::var_os("AZAMI_READ_PROBE").is_some() {',
    '        let mut request = request;\n        if std::env::var_os("AZAMI_READ_PROBE").is_some() {');
  replace(server, '        "ledger_api",\n        command_entry,',
    '        "ledger_api",\n        census = request.headers().get("x-azami-census").and_then(|tag| tag.to_str().ok()).unwrap_or(""),\n        command_entry,');
  replace(smoke, '            let url = azami_storage::test_postgres_url("AZAMI_CENSUS_URL").unwrap();',
    '            use tracing_subscriber::prelude::*;\n            let _scope = tracing::subscriber::set_default(tracing_subscriber::registry().with(CensusDriver));\n' +
    '            let url = azami_storage::test_postgres_url("AZAMI_CENSUS_URL").unwrap();');
  replace(smoke, test, read("driver-layer.rs") + "\n" + test);
  replace(smoke, 'child.env("AZAMI_READ_PROBE", "1");', 'child.env("AZAMI_READ_PROBE", &label);');
  const driver = process.env.AZAMI_CENSUS_DRIVER;
  const stream = `${driver}/src/connection/stream.rs`;
  replace(stream, '    pub(crate) server_version_num: Option<u32>,',
    '    pub(crate) server_version_num: Option<u32>,\n    pub(super) census_pid: u32,\n    census_sequence: u64,');
  replace(stream, '            server_version_num: None,',
    '            server_version_num: None,\n            census_pid: 0,\n            census_sequence: 0,');
  replace(stream, '        self.write(EncodeMessage(message))', `
        let kind = <_ as FrontendMessage>::FORMAT as u8;
        if matches!(kind, b'Q' | b'S') {
            self.census_sequence += 1;
            tracing::trace!(target: "census_driver", pid = self.census_pid as u64, sequence = self.census_sequence, kind = kind as u64);
        }
        self.write(EncodeMessage(message))`);
  replace(stream, 'fn write_msg(&mut self, message: impl FrontendMessage)',
    'fn write_msg<M: FrontendMessage>(&mut self, message: M)');
  replace(stream, 'let kind = <_ as FrontendMessage>::FORMAT as u8;', 'let kind = M::FORMAT as u8;');
  replace(`${driver}/src/connection/establish.rs`, '                    process_id = data.process_id;',
    '                    process_id = data.process_id;\n                    stream.census_pid = process_id;');
  const currentLock = readFileSync("Cargo.lock", "utf8");
  const driverStanza = currentLock.match(/name = "sqlx-postgres"[\s\S]*?(?=\[\[package\]\])/)?.[0];
  if (!driverStanza) throw Error("Missing SQLx PostgreSQL lock entry");
  replace("Cargo.lock", driverStanza, driverStanza.replace(/^(source|checksum) = .*\n/gm, ""));
}
