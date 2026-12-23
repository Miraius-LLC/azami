const smoke = Bun.file("apps/azami/tests/cli_smoke.rs");
const source = await smoke.text();
const marker = "        if addition == Addition::CloseRecovery {";
if (source.split(marker).length !== 2) throw new Error("Expected one placement fixture");
const overlay = await Bun.file(import.meta.dir + "/formation.rs.inc").text();
const node = await Bun.file(import.meta.dir + "/node.rs.inc").text();
await Bun.write(smoke, source.replace(marker, node + "\n" + overlay + "\n" + marker));

const tls = Bun.file("apps/azami/tests/worker_connection/private_ca.rs");
const tlsSource = await tls.text();
const start = "    async fn start(path: &Path, ca: &FixtureCa, expired: bool) -> Self {";
const database = '        let database = format!("sqlite://{}?mode=rwc", path.join("ledger.db").display());';
if (tlsSource.split(start).length !== 2 || tlsSource.split(database).length !== 2) {
  throw new Error("Expected one private-CA fixture constructor");
}
await Bun.write(tls, tlsSource.replace(start, start + `
        Self::start_with_database(path, ca, expired, None, false).await
    }

    async fn start_with_database(path: &Path, ca: &FixtureCa, expired: bool, pg: Option<&str>, recovering: bool) -> Self {`)
  .replace(database, "        let database = pg.map(str::to_owned).unwrap_or_else(|| " + database.trim().slice("let database = ".length, -1) + ");")
  .replace("        source.push_str(&format!(", `        if recovering {
            source.push_str("enrollment_recovery_required = true\\n");
        }
        source.push_str(&format!(`)
  .replace("hex::encode(Sha256::digest(BOOTSTRAP)),", `hex::encode(Sha256::digest(if recovering { "fixture-new-bootstrap-authority" } else { BOOTSTRAP })),`));
const enrollment = Bun.file("apps/azami/tests/worker_connection/code_enrollment_trust.rs");
const server = await Bun.file(import.meta.dir + "/server.rs.inc").text();
await Bun.write(enrollment, (await enrollment.text()) + server);
