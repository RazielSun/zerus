//! Installed boards opt into per-installation bearer credentials. The local
//! desktop has a distinct owner entry point. No payload selects that entry.
use super::{Action, Error, Request, Result, MAX_REVISION};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MEMBERS: i64 = 128;
pub(super) struct Principal {
    pub id: String,
    role: String,
}

impl Principal {
    pub fn lead(&self) -> bool {
        self.role != "member"
    }
    pub fn protected(&self) -> bool {
        self.role != "local"
    }
    pub fn worker(&self, task: &Value) -> bool {
        match task["memberId"].as_str() {
            Some(id) => !self.lead() && id == self.id,
            None => self.lead(),
        }
    }
}

fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn epoch(
    key: &str,
    id: &str,
    api: &str,
    binding: Option<&super::Binding>,
    actor: &str,
) -> Result<String> {
    Ok(hash(
        serde_json::to_vec(&(key, id, api, binding, actor)).map_err(|_| Error::Storage)?,
    ))
}

pub(super) fn owner_epoch(key: &str, id: &str) -> Result<String> {
    epoch(key, id, super::WORKSPACE, None, "owner")
}

pub(super) fn authorize(
    db: &Connection,
    req: &Request,
    window: bool,
    key: &str,
    reply: &mut Value,
) -> Result<Principal> {
    let locked = db.query_row("SELECT protected FROM owner WHERE singleton=1", [], |row| {
        row.get::<_, bool>(0)
    })?;
    let (id, role) = match (locked, req.token.as_deref(), window) {
        (false, None, _) => ("local".to_owned(), "local".to_owned()),
        (false, Some(_), _) | (true, None, false) => return Err(Error::Permissions),
        (true, None, true) => ("owner".to_owned(), "owner".to_owned()),
        (true, Some(token), _) => db
            .query_row(
                "SELECT member,role FROM members WHERE fingerprint=?1",
                [hash(token)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Permissions)?,
    };
    if !matches!(role.as_str(), "local" | "owner" | "lead" | "member") {
        return Err(Error::Storage);
    }
    // A resume point must never cross installation, privilege or selection.
    // Package version changes still require fresh independent package pins.
    let epoch = epoch(key, &req.id, &req.api, req.binding.as_ref(), &id)?;
    if req.epoch.as_deref().is_some_and(|s| s != epoch) {
        return Err(Error::Stale);
    }
    reply["epoch"] = json!(epoch);
    reply["actor"] = json!(id);
    reply["role"] = json!(role);
    reply["protected"] = json!(locked);
    Ok(Principal { id, role })
}

pub(super) fn check_member(db: &Connection, id: &str) -> Result<()> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM members WHERE member=?1 AND role='member')",
        [id],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(Error::Permissions);
    }
    Ok(())
}

pub(super) fn listing(db: &Connection, principal: &Principal, reply: &mut Value) -> Result<()> {
    if !principal.lead() || !principal.protected() {
        return Err(Error::Permissions);
    }
    let mut statement = db.prepare("SELECT member,role FROM members ORDER BY rowid LIMIT ?1")?;
    let all = statement
        .query_map([MEMBERS + 1], |row| {
            Ok(json!({
                "memberId":row.get::<_,String>(0)?,"role":row.get::<_,String>(1)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if all.len() as i64 > MEMBERS {
        return Err(Error::Limit);
    }
    reply["members"] = json!(all);
    Ok(())
}

pub(super) fn management_receipt(
    db: &Connection,
    req: &Request,
    principal: &Principal,
) -> Result<Option<Value>> {
    if req.binding.is_some() || !principal.lead() {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT revision,actor,verb,member,role FROM decisions WHERE request=?1",
            [&req.request_id],
            |row| {
                Ok(
                    json!({"requestId":req.request_id,"revision":row.get::<_,i64>(0)?,
            "actor":row.get::<_,String>(1)?,"action":row.get::<_,String>(2)?,
            "memberId":row.get::<_,String>(3)?,"role":row.get::<_,String>(4)?}),
                )
            },
        )
        .optional()?)
}

pub(super) fn manage(
    db: &Connection,
    req: &Request,
    principal: &Principal,
    revision: u64,
    reply: &mut Value,
) -> Result<()> {
    use Action::*;
    if !principal.lead() || (req.action == Protect) == principal.protected() {
        return Err(Error::Permissions);
    }
    if revision > MAX_REVISION {
        return Err(Error::Limit);
    }
    let (member, role) = match req.action {
        Protect | Grant => {
            if db.query_row("SELECT count(*) FROM members", [], |row| {
                row.get::<_, i64>(0)
            })? >= MEMBERS
            {
                return Err(Error::Limit);
            }
            if req.action == Protect {
                super::jobs::ensure_removable(db)?;
                db.execute("UPDATE owner SET protected=1 WHERE singleton=1", [])?;
            }
            let role = req.role.clone().unwrap_or_else(|| "lead".to_owned());
            let id = Uuid::new_v4().to_string();
            let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            db.execute(
                "INSERT INTO members(member,role,fingerprint) VALUES(?,?,?)",
                params![id, role, hash(&token)],
            )?;
            // Only the successful foreground response contains the credential.
            // Neither receipts, history nor storage contain the bearer secret.
            reply["credential"] = json!({"memberId":id,"role":role,"token":token});
            (id, role)
        }
        Revoke => {
            let member = req.member_id.as_ref().ok_or(Error::Invalid)?;
            if member == &principal.id {
                return Err(Error::Permissions);
            }
            let role: String = db
                .query_row(
                    "DELETE FROM members WHERE member=?1 RETURNING role",
                    [member],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::Conflict)?;
            (member.clone(), role)
        }
        _ => return Err(Error::Invalid),
    };
    let verb = serde_json::to_value(req.action).map_err(|_| Error::Invalid)?;
    db.execute(
        "INSERT INTO decisions(revision,request,actor,verb,member,role) VALUES(?,?,?,?,?,?)",
        params![
            revision as i64,
            req.request_id,
            principal.id,
            verb.as_str(),
            member,
            role
        ],
    )?;
    reply["receipt"] = management_receipt(db, req, principal)?.ok_or(Error::Storage)?;
    reply["revision"] = json!(revision);
    // actor/role/epoch describe the principal making the decision.
    // The issued credential has a distinct scope on the next read.
    reply["protected"] = json!(true);
    Ok(())
}
