use super::KnowledgePage;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};

// Hash field boundaries as well as bytes: NULL originals, page numbers and page
// splits must not collapse into a different content object's identity.
pub(super) fn store(
    connection: &Connection,
    bytes: Option<&[u8]>,
    pages: &[KnowledgePage],
) -> rusqlite::Result<i64> {
    let mut hash = Sha256::new();
    hash.update([u8::from(bytes.is_some())]);
    if let Some(bytes) = bytes {
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    for page in pages {
        hash.update(page.page.to_be_bytes());
        hash.update((page.text.len() as u64).to_be_bytes());
        hash.update(page.text.as_bytes());
    }
    let fingerprint = format!("{:x}", hash.finalize());
    if let Some(id) = connection
        .query_row(
            "SELECT id FROM knowledge_contents WHERE fingerprint=?1",
            [&fingerprint],
            |row| row.get(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    connection.execute(
        "INSERT INTO knowledge_contents(fingerprint,file_bytes) VALUES(?1,?2)",
        params![fingerprint, bytes],
    )?;
    let id = connection.last_insert_rowid();
    for page in pages {
        connection.execute(
            "INSERT INTO knowledge_content_pages(content_id,page,text) VALUES(?1,?2,?3)",
            params![id, page.page, page.text],
        )?;
    }
    Ok(id)
}

pub(crate) fn migrate(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.pragma_update(None, "secure_delete", "ON")?;
    transaction.execute_batch(
        "CREATE TABLE knowledge_contents (
            id INTEGER PRIMARY KEY,
            fingerprint TEXT NOT NULL UNIQUE,
            file_bytes BLOB
        );
        CREATE TABLE knowledge_content_pages (
            content_id INTEGER NOT NULL REFERENCES knowledge_contents(id) ON DELETE CASCADE,
            page INTEGER NOT NULL,
            text TEXT NOT NULL,
            PRIMARY KEY(content_id,page)
        );
        CREATE TABLE knowledge_versions_v5 (
            document_id INTEGER NOT NULL REFERENCES knowledge_documents(id) ON DELETE RESTRICT,
            version INTEGER NOT NULL,
            format TEXT NOT NULL,
            file_name TEXT NOT NULL,
            digest TEXT NOT NULL,
            content_id INTEGER NOT NULL REFERENCES knowledge_contents(id) ON DELETE RESTRICT,
            created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
            PRIMARY KEY(document_id,version)
        );",
    )?;
    {
        let mut versions = transaction.prepare(
            "SELECT document_id,version,format,file_name,digest,file_bytes,created_at
             FROM knowledge_versions ORDER BY document_id,version",
        )?;
        let mut rows = versions.query([])?;
        while let Some(row) = rows.next()? {
            let document_id: i64 = row.get(0)?;
            let version: i64 = row.get(1)?;
            let bytes: Option<Vec<u8>> = row.get(5)?;
            let mut statement = transaction.prepare(
                "SELECT page,text FROM knowledge_pages WHERE document_id=?1 AND version=?2 ORDER BY page",
            )?;
            let pages = statement
                .query_map(params![document_id, version], |row| {
                    Ok(KnowledgePage {
                        page: row.get(0)?,
                        text: row.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let content_id = store(transaction, bytes.as_deref(), &pages)?;
            transaction.execute(
                "INSERT INTO knowledge_versions_v5(document_id,version,format,file_name,digest,content_id,created_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![document_id, version, row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?, row.get::<_, String>(4)?, content_id,
                    row.get::<_, String>(6)?],
            )?;
        }
    }
    transaction.execute_batch(
        "DROP TABLE knowledge_pages;
         DROP TABLE knowledge_versions;
         ALTER TABLE knowledge_versions_v5 RENAME TO knowledge_versions;
         CREATE INDEX knowledge_digest_idx ON knowledge_versions(digest);
         CREATE INDEX knowledge_content_idx ON knowledge_versions(content_id);",
    )
}
