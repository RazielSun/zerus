//! Catalog GETs grant short upload windows, one fixed-size row per phone.
//! An event poll, membership refresh or notification registration grants none.
use super::*;
use crate::db::{f, Tx};

const TTL: f64 = 30.0;
const COLUMNS: [&str; 4] = [
    "sessions_until",
    "projects_until",
    "accounts_until",
    "preview_until",
];

fn parts(v: &Value, at: f64) -> i64 {
    COLUMNS.iter().enumerate().fold(0, |mask, (n, column)| {
        mask | (i64::from(f(v, column) > at) << n)
    })
}

pub(super) fn view(name: Option<&str>) -> Result<i64> {
    Ok(match name {
        None => 15, // legacy phones need all sections including the archive preview
        Some("sessions") => 1,
        Some("projects") => 3,
        Some("tasks") => 2,
        Some("accounts") => 4,
        Some("machines") => 0,
        Some("all") => 7,
        _ => return Err(Error::BAD),
    })
}

impl Store {
    pub(super) async fn subscribe_catalog(&self, c: &Credential, mask: i64) -> Result<f64> {
        if c.role != Role::Device {
            return Err(Error::UNAUTHORIZED);
        }
        let mut t = self.db.begin().await?;
        self.authorized_tx(&mut t, c).await?;
        // Serialize simultaneous notification and UI reads even on first insert.
        t.one(
            "SELECT id FROM devices WHERE id=? AND workspace_id=? AND revoked=0 FOR UPDATE",
            args![&c.id, &c.workspace],
        )
        .await?
        .ok_or(Error::UNAUTHORIZED)?;
        let prior = t
            .one(
                "SELECT * FROM encrypted_catalog_readers WHERE device_id=? AND workspace_id=?",
                args![&c.id, &c.workspace],
            )
            .await?;
        let at = now();
        let prior = prior.filter(|row| f(row, "expires") > at && f(row, "expires") <= at + TTL);
        let fresh = prior
            .as_ref()
            .is_none_or(|row| parts(row, at) & mask != mask);
        let started = if fresh {
            at
        } else {
            f(prior.as_ref().unwrap(), "started")
        };
        let mut until = [0.; 4];
        for (n, column) in COLUMNS.iter().enumerate() {
            until[n] = if mask & (1 << n) != 0 {
                at + TTL
            } else {
                prior.as_ref().map_or(0., |row| f(row, column))
            };
        }
        t.exec("INSERT INTO encrypted_catalog_readers(device_id,workspace_id,started,expires,sessions_until,projects_until,accounts_until,preview_until)
                VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(device_id) DO UPDATE SET started=excluded.started,expires=excluded.expires,
                sessions_until=excluded.sessions_until,projects_until=excluded.projects_until,accounts_until=excluded.accounts_until,preview_until=excluded.preview_until",
            args![&c.id,&c.workspace,started,at+TTL,until[0],until[1],until[2],until[3]]).await?;
        let topic = format!("catalog:{}", c.workspace);
        if fresh {
            t.notify(&topic).await?;
        }
        t.commit().await?;
        if fresh {
            self.db.signal(topic);
        }
        Ok(started)
    }

    pub(crate) async fn catalog_pending(&self, c: &Credential, generation: &str) -> Result<bool> {
        let since = if generation == "idle" {
            0.0
        } else {
            let time = f64::from_bits(u64::from_str_radix(generation, 16).map_err(|_| Error::BAD)?);
            if generation.len() != 16 || !time.is_finite() || time < 0. {
                return Err(Error::BAD);
            }
            time
        };
        Ok(self.db.one("SELECT r.device_id FROM encrypted_catalog_readers r JOIN devices d ON d.id=r.device_id AND d.workspace_id=r.workspace_id WHERE r.workspace_id=? AND r.expires>? AND r.started>? AND d.revoked=0 LIMIT 1",
            args![&c.workspace,now(),since]).await?.is_some())
    }
}

/// Relative lifetimes avoid requiring synchronized endpoint clocks. Each reader
/// must still be a current phone in the connector's verified membership.
pub(super) async fn readers(t: &mut Tx, workspace: &str) -> Result<Value> {
    let at = now();
    let rows = t.all("SELECT r.* FROM encrypted_catalog_readers r JOIN devices d ON d.id=r.device_id AND d.workspace_id=r.workspace_id WHERE r.workspace_id=? AND r.expires>? AND d.revoked=0 ORDER BY r.expires,r.device_id LIMIT 4097",args![workspace,at]).await?;
    if rows.len() > 4096 {
        return Err(Error::BUSY);
    }
    let mut hints = Vec::new();
    for row in rows {
        let until = f(&row, "expires");
        let ttl = ((until - at) * 1000.) as u64;
        if (1..=30000).contains(&ttl) {
            hints.push(json!([
                row["device_id"],
                parts(&row, at),
                ttl,
                format!("{:016x}", f(&row, "started").to_bits())
            ]));
        }
    }
    Ok(Value::Array(hints))
}
