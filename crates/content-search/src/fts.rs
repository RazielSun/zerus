//! The FTS rowid is a local ordering key, never a document or cursor identity.
//! Each posting has exactly one owner: the legacy tree or the FTS index.
//! Readers merge bounded prefixes in one snapshot, including during conversion.
use super::*;
use rusqlite::functions::FunctionFlags;
use std::time::{Duration, Instant};

pub(super) type Key = (f64, i64, i64); // time, original id, physical id
pub(super) const START: Key = (f64::MAX, i64::MAX, i64::MAX);

#[derive(Clone, Copy)]
pub(super) struct Lane {
    terms: &'static str,
    documents: &'static str,
    legacy: &'static str,
    physical: &'static str,
    parent: &'static str,
}

pub(super) const MESSAGES: Lane = Lane {
    terms: "terms",
    documents: "messages",
    legacy: "grams",
    physical: "id",
    parent: "id",
};
pub(super) const PARTS: Lane = Lane {
    terms: "part_terms",
    documents: "message_parts",
    legacy: "part_grams",
    physical: "part",
    parent: "parent",
};

// Encode folded UTF-8 pairs as single ASCII tokens. Even quotes, punctuation,
// whitespace and NULs cannot become query syntax or token separators.
fn encode<'a>(pairs: impl IntoIterator<Item = &'a str>) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut tokens = String::new();
    for pair in pairs {
        if !tokens.is_empty() {
            tokens.push(' ');
        }
        for b in pair.bytes() {
            tokens.push(HEX[(b >> 4) as usize] as char);
            tokens.push(HEX[(b & 15) as usize] as char);
        }
    }
    tokens
}

pub(super) fn open(db: &Connection) -> Result<()> {
    // A contentless FTS delete needs the same terms as the original insert.
    // Reconstruct them from the still-present public body inside the delete
    // transaction, including cascades, replacement, eviction and retirement.
    db.create_scalar_function(
        "search_tokens",
        1,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| {
            let bytes = ctx.get_raw(0).as_str()?.as_bytes();
            if bytes.len() > BATCH_BYTES {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let message: Message = serde_json::from_slice(bytes)
                .map_err(|e| rusqlite::Error::UserFunctionError(e.into()))?;
            message
                .validate()
                .map_err(|e| rusqlite::Error::UserFunctionError(e.into()))?;
            Ok(encode(grams(&message.text).iter().map(String::as_str)))
        },
    )?;
    if exists(db, "fts_migration")? {
        return Ok(());
    }
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS fts_migration(
        lane TEXT PRIMARY KEY, after_id INTEGER NOT NULL, upper_id INTEGER NOT NULL)",
    )?;
    if !exists(&tx, "terms")? {
        MESSAGES.create(&tx)?;
        if exists(&tx, "message_parts")? {
            PARTS.create(&tx)?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn exists(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=?)",
        [name],
        |r| r.get(0),
    )
}

impl Lane {
    pub(super) fn create(self, db: &Connection) -> Result<()> {
        let Self {
            terms: t,
            documents: d,
            ..
        } = self;
        db.execute_batch(&format!("
            CREATE VIRTUAL TABLE {t} USING fts5(tokens,content='',detail=none,columnsize=0,tokenize='ascii');
            INSERT INTO {t}({t},rank) VALUES('secure-delete',1);
            CREATE TABLE {t}_order(slot INTEGER PRIMARY KEY, at REAL NOT NULL,
                parent INTEGER NOT NULL, id INTEGER NOT NULL UNIQUE, UNIQUE(at,parent,id));
            CREATE TRIGGER {t}_delete BEFORE DELETE ON {d} BEGIN
                INSERT INTO {t}({t},rowid,tokens)
                    SELECT 'delete',slot,search_tokens(old.body) FROM {t}_order WHERE id=old.id;
                DELETE FROM {t}_order WHERE id=old.id;
            END;
            INSERT INTO fts_migration SELECT '{t}',0,upper_id FROM
                (SELECT max(id) upper_id FROM {d}) WHERE upper_id IS NOT NULL;"))?;
        Ok(())
    }

    fn neighbor(self, db: &Connection, key: Key, previous: bool) -> Result<i64> {
        let (op, order, missing) = if previous {
            ("<", "DESC", 0)
        } else {
            (">=", "ASC", i64::MAX)
        };
        let mut stmt = db.prepare_cached(&format!(
            "SELECT slot FROM {}_order
            WHERE (at,parent,id){op}(?,?,?) ORDER BY at {order},parent {order},id {order} LIMIT 1",
            self.terms
        ))?;
        Ok(stmt
            .query_row(key, |row| row.get(0))
            .optional()?
            .unwrap_or(missing))
    }

    /// Positive IEEE-754 time bits preserve numeric order and leave room for
    /// ties. Limit each insert to two neighbor seeks. A saturated gap uses
    /// the existing ordered tree instead of renumbering an unbounded range.
    pub(super) fn insert(
        self,
        db: &Connection,
        key: Key,
        pairs: &BTreeSet<String>,
    ) -> Result<bool> {
        if pairs.is_empty() {
            return Ok(true);
        }
        let lo = self.neighbor(db, key, true)?;
        let hi = self.neighbor(db, key, false)?;
        if hi - lo <= 1 {
            return Ok(false);
        }
        let (at, parent, id) = key;
        let slot = (at.abs().to_bits() as i64).clamp(lo + 1, hi - 1);
        let t = self.terms;
        db.prepare_cached(&format!("INSERT INTO {t}_order VALUES(?,?,?,?)"))?
            .execute((slot, at, parent, id))?;
        db.prepare_cached(&format!("INSERT INTO {t}(rowid,tokens) VALUES(?,?)"))?
            .execute((slot, encode(pairs.iter().map(String::as_str))))?;
        Ok(true)
    }

    pub(super) fn queries(self) -> [String; 2] {
        let Self {
            terms: t,
            legacy: g,
            physical: id,
            parent,
            ..
        } = self;
        // Force FTS first so ORDER BY is consumed by its descending iterator.
        // Never order or filter an unbounded set of joined messages.
        let fts = format!(
            "SELECT o.at,o.parent,o.id FROM {t}(?1) f
            CROSS JOIN {t}_order o ON o.slot=f.rowid
            WHERE f.rowid<?2 ORDER BY f.rowid DESC LIMIT ?3"
        );
        let range = if id == parent {
            "(at,id)<(?2,?3) ORDER BY at DESC,id DESC"
        } else {
            "(at,parent,part)<(?2,?3,?4) ORDER BY at DESC,parent DESC,part DESC"
        };
        let legacy = format!("SELECT at,{parent},{id} FROM {g} WHERE gram=?1 AND {range} LIMIT ?5");
        [fts, legacy]
    }

    pub(super) fn prepare(self, db: &Connection) -> Result<Statements<'_>> {
        let [fts, legacy] = self.queries();
        Ok(Statements {
            lane: self,
            db,
            fts: db.prepare_cached(&fts)?,
            legacy: db.prepare_cached(&legacy)?,
        })
    }

    pub(super) fn sample(self, db: &Connection, pair: &str, bound: usize) -> Result<(usize, f64)> {
        let mut statements = self.prepare(db)?;
        let mut prefix = statements.prefix(pair, START, bound)?;
        let mut count = 0;
        let mut oldest = 0.0;
        while let Some((at, _, _)) = prefix.next()? {
            count += 1;
            oldest = at;
        }
        Ok((count, oldest))
    }
}

pub(super) struct Statements<'db> {
    lane: Lane,
    db: &'db Connection,
    fts: rusqlite::CachedStatement<'db>,
    legacy: rusqlite::CachedStatement<'db>,
}

impl Statements<'_> {
    pub(super) fn prefix(&mut self, pair: &str, before: Key, bound: usize) -> Result<Prefix<'_>> {
        let upper = self.lane.neighbor(self.db, before, false)?;
        Ok(Prefix {
            fts: self.fts.query((encode([pair]), upper, bound))?,
            legacy: self
                .legacy
                .query((pair, before.0, before.1, before.2, bound))?,
            fts_head: None,
            legacy_head: None,
            remaining: bound,
        })
    }
}

// One lookahead per ordered stream. In particular a one-hit proof step must
// not fetch the next 128 matches again for each verified result.
pub(super) struct Prefix<'a> {
    fts: rusqlite::Rows<'a>,
    legacy: rusqlite::Rows<'a>,
    fts_head: Option<Key>,
    legacy_head: Option<Key>,
    remaining: usize,
}

impl Prefix<'_> {
    pub(super) fn next(&mut self) -> Result<Option<Key>> {
        fn head(rows: &mut rusqlite::Rows<'_>) -> rusqlite::Result<Option<Key>> {
            rows.next()?
                .map(|r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .transpose()
        }
        if self.remaining == 0 {
            return Ok(None);
        }
        if self.fts_head.is_none() {
            self.fts_head = head(&mut self.fts)?;
        }
        if self.legacy_head.is_none() {
            self.legacy_head = head(&mut self.legacy)?;
        }
        self.remaining -= 1;
        Ok(if self.fts_head >= self.legacy_head {
            self.fts_head.take()
        } else {
            self.legacy_head.take()
        })
    }
}

impl Index {
    pub fn migration_pending(&self) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM fts_migration)", [], |r| {
                r.get(0)
            })?)
    }

    /// Convert one bounded prefix of the reverse posting index. This preserves
    /// the original SQLite timestamp bit-for-bit, without parsing bodies or
    /// opening source histories. Only the background writer advances the mark.
    pub fn migrate_page(&mut self) -> Result<bool> {
        if !self.migration_pending()? {
            return Ok(false);
        }
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let pending: Option<(String, i64, i64)> = tx
            .query_row(
                "SELECT lane,after_id,upper_id FROM fts_migration ORDER BY lane LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        // A diagnostic catch-up may have completed the last batch while
        // this writer was acquiring its transaction.
        let Some((name, mut after, upper)) = pending else {
            return Ok(false);
        };
        let lane = if name == MESSAGES.terms {
            MESSAGES
        } else {
            ensure!(name == PARTS.terms, "unknown search migration");
            PARTS
        };
        let Lane {
            legacy: g,
            physical: id,
            parent,
            ..
        } = lane;
        let deadline = Instant::now() + Duration::from_millis(200);
        let mut batch: Vec<(Key, BTreeSet<String>)> = Vec::new();
        let mut done = false;
        {
            let mut stmt = tx.prepare_cached(&format!(
                "SELECT at,{parent},{id},gram FROM {g}
                WHERE {id}>? AND {id}<=? ORDER BY {id} LIMIT ?"
            ))?;
            let mut rows = stmt.query((after, upper, BATCH_GRAMS + 1))?;
            for count in 0..=BATCH_GRAMS {
                let Some(row) = rows.next()? else {
                    done = true;
                    break;
                };
                let key: Key = (row.get(0)?, row.get(1)?, row.get(2)?);
                if batch.last().is_none_or(|(last, _)| last.2 != key.2) {
                    // Keep the usual scattered B-tree deletes small. One
                    // large document can still use the full posting budget.
                    if count >= 4096 || batch.len() == BATCH_DOCUMENTS {
                        break;
                    }
                    batch.push((key, BTreeSet::new()));
                } else if count == BATCH_GRAMS {
                    batch.pop();
                    break;
                }
                let (prior, pairs) = batch.last_mut().unwrap();
                let pair = row.get_ref(3)?.as_str()?;
                ensure!(
                    key == *prior && pair.chars().count() == 2,
                    "invalid legacy posting"
                );
                pairs.insert(pair.to_owned());
            }
        }
        ensure!(done || !batch.is_empty(), "oversized legacy posting list");
        for (key, pairs) in batch {
            if lane.insert(&tx, key, &pairs)? {
                tx.prepare_cached(&format!("DELETE FROM {g} WHERE {id}=?"))?
                    .execute([key.2])?;
            }
            after = key.2;
            if Instant::now() >= deadline {
                done = false;
                break;
            }
        }
        if done {
            tx.execute("DELETE FROM fts_migration WHERE lane=?", [name])?;
        } else {
            tx.execute(
                "UPDATE fts_migration SET after_id=? WHERE lane=?",
                (after, name),
            )?;
        }
        tx.commit()?;
        Ok(true)
    }
}
