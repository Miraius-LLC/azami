use std::{env, fs, io, path::PathBuf, process::Output};

use serde_json::Value;
use tokio::{process::Command, time::timeout_at};

use crate::{Result, World};

const FOREIGN_SCHEMA: &str = "CREATE TABLE other_application (marker TEXT NOT NULL); \
                             INSERT INTO other_application VALUES ('retain this record');";

impl World {
    /// Restore a backup made after the last Server and Worker have stopped.
    pub(crate) async fn restore_quiescent_ledger(&mut self) -> Result<()> {
        assert!(
            self.worker.is_none()
                && self
                    .server
                    .as_ref()
                    .is_some_and(|child| child.id().is_none()),
            "stop the Worker and Server before taking the backup"
        );
        let restored = if self.postgres.is_some() {
            self.restore_postgres().await?
        } else {
            self.restore_sqlite().await?
        };
        let path = self.root().join("server.toml");
        let original = fs::read_to_string(&path)?;
        let mut lines = String::new();
        for line in original.lines() {
            if line.starts_with("database_url = ") {
                lines.push_str(&format!("database_url = {restored:?}"));
            } else {
                lines.push_str(line);
            }
            lines.push('\n');
        }
        assert_ne!(original, lines, "select a separate restored Ledger");
        fs::write(path, lines)?;
        self.start_server().await?;
        self.start_worker().await
    }

    async fn restore_sqlite(&self) -> Result<String> {
        self.restore_tool("sqlite3", &["ledger.db", ".backup 'backup.sqlite'"])
            .await?;
        fs::copy(
            self.root().join("backup.sqlite"),
            self.root().join("restored.sqlite"),
        )?;
        let integrity = self
            .restore_tool("sqlite3", &["restored.sqlite", "PRAGMA integrity_check;"])
            .await?;
        assert_eq!(
            integrity.trim_ascii(),
            b"ok",
            "restored SQLite integrity check"
        );

        // This database belongs to a different application. It is never a live Ledger.
        let foreign = self.root().join("foreign.sqlite");
        self.restore_tool("sqlite3", &["foreign.sqlite", FOREIGN_SCHEMA])
            .await?;
        let before = fs::read(&foreign)?;
        self.refuse_foreign_ledger("sqlite://foreign.sqlite?mode=rw")
            .await?;
        assert!(
            before == fs::read(&foreign)?,
            "refusal changed the SQLite database"
        );
        Ok("sqlite://restored.sqlite?mode=rw".into())
    }

    async fn restore_postgres(&self) -> Result<String> {
        self.restore_tool(
            "pg_dump",
            &["--format=custom", "--file=backup.dump", "postgres"],
        )
        .await?;
        self.restore_tool("createdb", &["--maintenance-db=postgres", "restored"])
            .await?;
        self.restore_tool(
            "pg_restore",
            &["--exit-on-error", "--dbname=restored", "backup.dump"],
        )
        .await?;

        self.restore_tool("createdb", &["--maintenance-db=postgres", "foreign_db"])
            .await?;
        self.restore_tool(
            "psql",
            &[
                "-X",
                "--set=ON_ERROR_STOP=1",
                "--dbname=foreign_db",
                "--command",
                FOREIGN_SCHEMA,
            ],
        )
        .await?;
        let dump = [
            "--restrict-key=AzamiRestoreComparison",
            "--format=plain",
            "foreign_db",
        ];
        let before = self.restore_tool("pg_dump", &dump).await?;
        self.refuse_foreign_ledger(&self.restore_postgres_url("foreign_db"))
            .await?;
        assert!(
            before == self.restore_tool("pg_dump", &dump).await?,
            "refusal changed the PostgreSQL database"
        );
        Ok(self.restore_postgres_url("restored"))
    }

    fn restore_postgres_url(&self, database: &str) -> String {
        format!(
            "postgresql://postgres@localhost/{database}?host={}&sslmode=disable",
            self.root().join("pg-socket").display()
        )
    }

    async fn refuse_foreign_ledger(&self, url: &str) -> Result<()> {
        let mut server = self.cli()?;
        server
            .args(["--json", "server", "start", "--config", "server.toml"])
            .env("AZAMI_DATABASE_URL", url);
        let output = timeout_at(self.deadline.at(), server.output()).await??;
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(1),
            "foreign Ledger startup: {diagnostic}"
        );
        assert!(
            diagnostic
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .any(|entry| entry["code"] == "ledger_unrecognized"),
            "missing incompatible-Ledger diagnostic: {diagnostic}"
        );
        println!("Rejected incompatible Ledger (exit 1)");
        Ok(())
    }

    async fn restore_tool(&self, program: &str, args: &[&str]) -> Result<Vec<u8>> {
        let mut command = if self.postgres.is_some() {
            let bin = env::var_os("AZAMI_E2E_POSTGRES_BIN")
                .map(PathBuf::from)
                .ok_or_else(|| io::Error::other("runner did not resolve PostgreSQL 19"))?;
            let mut command = Command::new(bin.join(program));
            command
                .env_clear()
                .env("PGHOST", self.root().join("pg-socket"))
                .env("PGUSER", "postgres");
            command
        } else {
            let mut command = Command::new(program);
            command
                .env_clear()
                .env("PATH", env::var_os("PATH").unwrap_or_default());
            command
        };
        command
            .args(args)
            .current_dir(self.root())
            .env("HOME", self.root().join("home"))
            .env("LC_ALL", "C")
            .kill_on_drop(true);
        let output: Output = timeout_at(self.deadline.at(), command.output()).await??;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "{program} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ))
            .into());
        }
        Ok(output.stdout)
    }
}
