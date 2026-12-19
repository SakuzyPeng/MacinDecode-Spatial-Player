//! Rebuild outstanding decisions from verified rows. Only an explicit
//! decision needs persistence, using the existing v2 metadata table.

use super::{
    Connection, FileStamp, MediaId, PathBuf, Result, Store, decode_path, encode_path, is_missing,
    params, probe,
};

/// The exact files that were shown. A later Locate, replacement or returning
/// drive must invalidate the offer, even when the row IDs are unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkPrompt {
    pub found: (MediaId, PathBuf),
    pub missing: Vec<(MediaId, PathBuf)>,
    pub(super) content_id: String,
    pub(super) stamp: FileStamp,
}

impl RelinkPrompt {
    fn key(&self) -> String {
        format!("relink-dismissed-v1/{}", self.found.0.0)
    }

    fn decision(&self) -> Result<String> {
        let missing: Vec<_> = self
            .missing
            .iter()
            .map(|(id, path)| (*id, encode_path(path)))
            .collect();
        Ok(serde_json::to_string(&(
            &self.content_id,
            &self.stamp,
            encode_path(&self.found.1),
            missing,
        ))?)
    }

    fn dismissed(&self, db: &Connection) -> Result<bool> {
        Ok(db
            .prepare_cached("SELECT 1 FROM metadata WHERE key=?1 AND value=?2")?
            .exists(params![self.key(), self.decision()?])?)
    }

    fn dismiss(&self, tx: &Connection) -> Result<()> {
        tx.execute(
            "INSERT INTO metadata(key,value) VALUES(?1,?2)
                    ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![self.key(), self.decision()?],
        )?;
        Ok(())
    }
}

impl Store {
    /// Recheck only groups with at least two copies. Unanswered offers
    /// survive a restart without rereading any audio.
    pub fn pending_relinks(&self) -> Result<Vec<RelinkPrompt>> {
        let mut groups = self.connection.prepare(
            "SELECT content_id FROM media WHERE content_id IS NOT NULL
             GROUP BY content_id HAVING count(*) > 1",
        )?;
        let mut prompts = Vec::new();
        for row in groups.query_map([], |r| r.get::<_, String>(0))? {
            prompts.extend(for_content(&self.connection, &row?)?);
        }
        Ok(prompts)
    }
}

/// Walk a group once, even when there are many copies. Missing rows retain
/// their verified ID; a present row needs a current stamp to be offered.
pub(super) fn for_content(tx: &Connection, content: &str) -> Result<Vec<RelinkPrompt>> {
    let mut query = tx.prepare_cached(
        "SELECT m.id,m.path,p.stamp FROM media m
         LEFT JOIN media_probe p ON p.media_id=m.id
         WHERE m.content_id=?1 ORDER BY m.id",
    )?;
    let mut rows = query.query([content])?;
    let mut missing = Vec::new();
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let id = MediaId(row.get(0)?);
        let path = decode_path(row.get(1)?)?;
        if is_missing(&path) {
            missing.push((id, path));
        } else if let Some(probed) = row.get::<_, Option<String>>(2)?
            && let Ok(stamp) = FileStamp::of(&path)
            && probe::stamp_matches(&probed, &stamp)
        {
            found.push(((id, path), stamp));
        }
    }
    let mut prompts = Vec::new();
    if !missing.is_empty() {
        for (found, stamp) in found {
            let prompt = RelinkPrompt {
                found,
                stamp,
                content_id: content.to_owned(),
                missing: missing.clone(),
            };
            if !prompt.dismissed(tx)? {
                prompts.push(prompt);
            }
        }
    }
    Ok(prompts)
}

/// Re-read the database and the filesystem inside the playlist transaction.
/// A stale click cannot merge a different pair or dismiss a newer offer.
pub(super) fn resolve(
    tx: &Connection,
    prompt: &RelinkPrompt,
    from: Option<MediaId>,
) -> Result<String> {
    if !for_content(tx, &prompt.content_id)?.contains(prompt) {
        return Err(
            "These files changed since the offer. Scan again to check their locations".into(),
        );
    }
    let Some(from) = from else {
        prompt.dismiss(tx)?;
        return Ok(String::new());
    };
    if !prompt.missing.iter().any(|(id, _)| *id == from) {
        return Err("That file was not offered for relinking".into());
    }
    let into = prompt.found.0;
    let message = merge(tx, from, into)?;
    // The offer asks the user to choose one of several possible originals.
    // Remember that choice for any remaining candidates in the same offer.
    if let Some(remaining) = for_content(tx, &prompt.content_id)?
        .into_iter()
        .find(|p| p.found.0 == into)
    {
        remaining.dismiss(tx)?;
    }
    Ok(message)
}

/// Moves every playlist entry of `from` onto `into`, as the user confirmed
/// from a prompt. A playlist holding both keeps the entry it already had for
/// `into`. The emptied row goes when no folder holds it.
fn merge(tx: &Connection, from: MediaId, into: MediaId) -> Result<String> {
    tx.execute(
        "DELETE FROM entries WHERE media_id=?1
         AND playlist_id IN (SELECT playlist_id FROM entries WHERE media_id=?2)",
        params![from.0, into.0],
    )?;
    let moved = tx.execute(
        "UPDATE entries SET media_id=?1 WHERE media_id=?2",
        params![into.0, from.0],
    )?;
    tx.execute(
        "DELETE FROM media WHERE id=?1 AND root_id IS NULL
         AND NOT EXISTS(SELECT 1 FROM entries WHERE media_id=?1)",
        [from.0],
    )?;
    Ok(format!(
        "Merged; {moved} playlist entries now point to the found file"
    ))
}
