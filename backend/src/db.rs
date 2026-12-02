use anyhow::{ensure, Context};
use sha2::{Digest, Sha384};
use sqlx::{migrate::Migrate, Connection, PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::errors::Error;

const SIGNATURE: &str = include_str!("legacy_schema_signature.sql");

async fn signature(conn: &mut PgConnection, schema: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<String> = sqlx::query_scalar(SIGNATURE)
        .bind(schema)
        .fetch_all(conn)
        .await?;
    Ok(rows.into_iter().map(|s| s.replace("\r\n", "\n")).collect())
}

// Check the DDL in an isolated schema and roll it back before adopting existing data.
async fn validate_legacy(conn: &mut PgConnection, initial: &str) -> anyhow::Result<()> {
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&mut *conn)
        .await?;
    let actual = signature(conn, &schema).await?;
    ensure!(
        !actual.is_empty(),
        "refusing to migrate a nonempty schema without the Abrial baseline"
    );
    let reference = format!("abrial_baseline_{}", Uuid::new_v4().simple());
    let mut probe = conn.begin().await?;
    sqlx::raw_sql(&format!("CREATE SCHEMA {reference}"))
        .execute(&mut *probe)
        .await?;
    sqlx::query("SELECT set_config('search_path', format('%I, %s', $1::text, current_setting('search_path')), true)")
        .bind(&reference).execute(&mut *probe).await?;
    sqlx::raw_sql(initial).execute(&mut *probe).await?;
    let expected = signature(&mut probe, &reference).await?;
    probe.rollback().await?;
    ensure!(
        actual == expected,
        "existing Abrial tables differ from migration 001; review the schema before upgrading"
    );
    Ok(())
}

pub async fn migrate(conn: &mut PgConnection) -> anyhow::Result<()> {
    let mut migrator = sqlx::migrate!("./migrations");
    let baseline = migrator
        .iter()
        .find(|m| m.version == 1)
        .context("missing initial migration")?;
    // Use SQLx's own advisory lock for the entire adoption and migration sequence.
    // The caller supplies a dedicated connection; closing it also releases locks on error.
    conn.lock().await?;
    let mut tx = conn.begin().await?;
    tx.ensure_migrations_table().await?;
    let checksum: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version=1 AND success")
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(recorded) = checksum {
        let lf = baseline.sql.replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        if recorded != baseline.checksum.as_ref()
            && [lf.as_bytes(), crlf.as_bytes()]
                .iter()
                .any(|text| Sha384::digest(text)[..] == recorded[..])
        {
            sqlx::query("UPDATE _sqlx_migrations SET checksum=$1 WHERE version=1")
                .bind(baseline.checksum.as_ref())
                .execute(&mut *tx)
                .await?;
        }
    } else {
        let has_tables: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
             WHERE n.nspname=current_schema() AND c.relname <> '_sqlx_migrations'
             AND c.relkind IN ('r','p','v','m','f','S'))",
        )
        .fetch_one(&mut *tx)
        .await?;
        if has_tables {
            validate_legacy(&mut tx, &baseline.sql).await?;
            sqlx::query(
                "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time)
                         VALUES(1,$1,true,$2,0)",
            )
            .bind(baseline.description.as_ref())
            .bind(baseline.checksum.as_ref())
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    migrator.set_locking(false);
    migrator.run(&mut *conn).await?;
    conn.unlock().await?;
    Ok(())
}

pub async fn write_transaction<'a>(
    pool: &'a PgPool,
    user: &str,
) -> Result<Transaction<'a, Postgres>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('abrial.actor', $1, true)")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
