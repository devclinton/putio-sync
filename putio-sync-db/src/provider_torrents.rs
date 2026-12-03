//! Which torrents putio-sync added to a provider, and which of their files are done
//! (feature 071, FR-018). Real-Debrid keeps nothing of the kind itself, so without
//! these a restart would forget them: `existing = "ignore"` would lose putio-sync's own
//! torrents, and a torrent half downloaded would wait for files already deleted.

use super::error::{tracked, DbError};
use putio_sync_client::{ClientError, ClientResult, Kept, Ledger};
use putio_sync_telemetry::DbOp;
use sqlx::{Row, SqlitePool};
use std::future::Future;
use std::pin::Pin;

type Boxed<'a, T> = Pin<Box<dyn Future<Output = ClientResult<T>> + Send + 'a>>;

/// The database as a provider's [`Ledger`]
#[derive(Clone)]
pub struct DbLedger {
    pool: SqlitePool,
}

impl DbLedger {
    /// A ledger kept in `pool`
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Everything kept for `provider`
    pub async fn kept(&self, provider: &str) -> Result<Kept, DbError> {
        let failed = || tracked(DbOp::Other, "Failed to read the provider's torrents");
        let mut kept = Kept::default();
        let rows = sqlx::query("SELECT torrent FROM provider_torrents WHERE provider = ?")
            .bind(provider)
            .fetch_all(&self.pool)
            .await
            .map_err(failed())?;
        for row in rows {
            kept.ours.insert(row.try_get("torrent").map_err(failed())?);
        }
        let rows = sqlx::query("SELECT torrent, file FROM provider_file_marks WHERE provider = ?")
            .bind(provider)
            .fetch_all(&self.pool)
            .await
            .map_err(failed())?;
        for row in rows {
            let torrent: String = row.try_get("torrent").map_err(failed())?;
            let file: i64 = row.try_get("file").map_err(failed())?;
            kept.marks.entry(torrent).or_default().insert(file);
        }
        Ok(kept)
    }

    /// `torrent` was added by putio-sync
    pub async fn add(&self, provider: &str, torrent: &str) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO provider_torrents (provider, torrent) VALUES (?, ?) \
             ON CONFLICT(provider, torrent) DO NOTHING",
        )
        .bind(provider)
        .bind(torrent)
        .execute(&self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to save a provider's torrent"))?;
        Ok(())
    }

    /// `file` of `torrent` is done
    pub async fn add_mark(&self, provider: &str, torrent: &str, file: i64) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO provider_file_marks (provider, torrent, file) VALUES (?, ?, ?) \
             ON CONFLICT(provider, torrent, file) DO NOTHING",
        )
        .bind(provider)
        .bind(torrent)
        .bind(file)
        .execute(&self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to save a done file"))?;
        Ok(())
    }

    /// Drop `torrent` and its marks
    pub async fn remove(&self, provider: &str, torrent: &str) -> Result<(), DbError> {
        let failed = || tracked(DbOp::Other, "Failed to drop a provider's torrent");
        let mut tx = self.pool.begin().await.map_err(failed())?;
        for sql in [
            "DELETE FROM provider_torrents WHERE provider = ? AND torrent = ?",
            "DELETE FROM provider_file_marks WHERE provider = ? AND torrent = ?",
        ] {
            sqlx::query(sql)
                .bind(provider)
                .bind(torrent)
                .execute(&mut *tx)
                .await
                .map_err(failed())?;
        }
        tx.commit().await.map_err(failed())?;
        Ok(())
    }
}

fn client(e: DbError) -> ClientError {
    ClientError::InternalError(e.to_string())
}

impl Ledger for DbLedger {
    fn load<'a>(&'a self, provider: &'a str) -> Boxed<'a, Kept> {
        Box::pin(async move { self.kept(provider).await.map_err(client) })
    }

    fn added<'a>(&'a self, provider: &'a str, torrent: &'a str) -> Boxed<'a, ()> {
        Box::pin(async move { self.add(provider, torrent).await.map_err(client) })
    }

    fn mark<'a>(&'a self, provider: &'a str, torrent: &'a str, file: i64) -> Boxed<'a, ()> {
        Box::pin(async move { self.add_mark(provider, torrent, file).await.map_err(client) })
    }

    fn forget<'a>(&'a self, provider: &'a str, torrent: &'a str) -> Boxed<'a, ()> {
        Box::pin(async move { self.remove(provider, torrent).await.map_err(client) })
    }
}

#[cfg(test)]
mod tests {
    use crate::Database;
    use putio_sync_client::Ledger;

    #[tokio::test]
    async fn torrents_and_marks_outlive_the_connection_and_go_with_their_torrent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let db = Database::new(&path).await.unwrap();
            let ledger = db.ledger();
            ledger.added("real-debrid", "ABC").await.unwrap();
            ledger.added("real-debrid", "ABC").await.unwrap();
            ledger.added("real-debrid", "DEF").await.unwrap();
            ledger.added("other", "ABC").await.unwrap();
            ledger.mark("real-debrid", "ABC", 2).await.unwrap();
            ledger.mark("real-debrid", "ABC", 2).await.unwrap();
            ledger.mark("real-debrid", "ABC", 3).await.unwrap();
            db.close().await.unwrap();
        }
        let db = Database::new(&path).await.unwrap();
        let ledger = db.ledger();
        let kept = ledger.load("real-debrid").await.unwrap();
        assert_eq!(kept.ours.len(), 2);
        assert!(kept.ours.contains("ABC") && kept.ours.contains("DEF"));
        assert_eq!(kept.marks["ABC"].len(), 2);

        ledger.forget("real-debrid", "ABC").await.unwrap();
        let kept = ledger.load("real-debrid").await.unwrap();
        assert_eq!(kept.ours.iter().collect::<Vec<_>>(), ["DEF"]);
        assert!(kept.marks.is_empty());
        // Another provider's row with the same torrent id stays
        assert!(ledger.load("other").await.unwrap().ours.contains("ABC"));
    }
}
