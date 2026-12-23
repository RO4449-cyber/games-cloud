//! Save branches: several named playthroughs of one game, one of them in the save
//! folder at a time. Every playthrough is an ordinary tagged snapshot, so switching
//! is "back up what's there, then restore the other one" with all the usual checks.

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::backup::{self, BackupOutcome, BackupRequest, Ctx};
use crate::error::{AppError, AppResult};

const FIRST: &str = "Main";
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub id: String,
    pub game_id: String,
    pub name: String,
    pub active: bool,
    /// When its saves were last put aside; for the active one, when it was last switched to.
    pub updated_at: String,
    pub snapshot_id: Option<String>,
}

pub fn list(ctx: &Ctx, game_id: &str) -> AppResult<Vec<Branch>> {
    let conn = ctx.conn()?;
    let rows = conn
        .prepare("SELECT id, game_id, name, active, updated_at, snapshot_id FROM save_branches WHERE game_id = ?1 ORDER BY active DESC, updated_at DESC")?
        .query_map([game_id], |r| {
            Ok(Branch { id: r.get(0)?, game_id: r.get(1)?, name: r.get(2)?, active: r.get(3)?, updated_at: r.get(4)?, snapshot_id: r.get(5)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn get(ctx: &Ctx, id: &str) -> AppResult<Branch> {
    let game: Option<String> = ctx.conn()?.query_row("SELECT game_id FROM save_branches WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    let missing = || AppError::Msg("That playthrough no longer exists".into());
    list(ctx, &game.ok_or_else(missing)?)?.into_iter().find(|b| b.id == id).ok_or_else(missing)
}

fn clean(name: &str) -> AppResult<String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match n.chars().count() {
        0 => Err(AppError::Msg("Give the playthrough a name".into())),
        1..=MAX_NAME => Ok(n),
        _ => Err(AppError::Msg(format!("Playthrough names can be up to {MAX_NAME} characters"))),
    }
}

fn taken(all: &[Branch], name: &str, except: &str) -> AppResult<()> {
    match all.iter().find(|b| b.id != except && b.name.to_lowercase() == name.to_lowercase()) {
        Some(b) => Err(AppError::Msg(format!("You already have a playthrough called {}", b.name))),
        None => Ok(()),
    }
}

fn label(name: &str) -> String {
    format!("Playthrough: {name}")
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Back up the live saves as playthrough `name`. `None` when there is nothing to save.
fn put_aside(ctx: &Ctx, game_id: &str, name: &str) -> AppResult<Option<String>> {
    match backup::backup(ctx, BackupRequest { game_id, kind: "manual", tag: Some(&label(name)), force: false }) {
        Ok(BackupOutcome::Created { snapshot, .. }) => Ok(Some(snapshot.id)),
        Ok(BackupOutcome::Unchanged { snapshot_id }) => Ok(Some(snapshot_id)),
        // Never replace a good playthrough with something that looks broken.
        Ok(BackupOutcome::Blocked { warnings }) => Err(AppError::Msg(format!(
            "Your current saves look unusual, so nothing was changed: {}. If that's expected, use Back up now first, then try again",
            warnings.join("; ")
        ))),
        Err(AppError::Msg(m)) if m.starts_with("No save files found") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Point a branch at its newest snapshot. The one it replaces goes back to normal retention.
fn point(ctx: &Ctx, b: &Branch, snap: &str) -> AppResult<()> {
    let conn = ctx.conn()?;
    conn.execute("UPDATE save_branches SET snapshot_id = ?2, updated_at = ?3 WHERE id = ?1", params![b.id, snap, now()])?;
    if let Some(old) = b.snapshot_id.as_deref().filter(|o| *o != snap) {
        conn.execute(
            "UPDATE snapshots SET tag = NULL WHERE id = ?1 AND tag LIKE 'Playthrough: %'
               AND NOT EXISTS (SELECT 1 FROM save_branches WHERE snapshot_id = ?1)",
            [old],
        )?;
    }
    Ok(())
}

/// Start a new playthrough from the current saves. They are put aside as the old one first.
pub fn create(ctx: &Ctx, game_id: &str, name: &str) -> AppResult<Vec<Branch>> {
    let name = clean(name)?;
    let all = list(ctx, game_id)?;
    taken(&all, &name, "")?;
    let current = all.iter().find(|b| b.active);
    if current.is_none() && name.to_lowercase() == FIRST.to_lowercase() {
        return Err(AppError::Msg(format!("{FIRST} is the name of your current playthrough — pick another one")));
    }
    let snap = put_aside(ctx, game_id, current.map_or(FIRST, |b| &b.name))?
        .ok_or_else(|| AppError::Msg("There are no saves yet. Play once, then start another playthrough".into()))?;
    if let Some(b) = current {
        point(ctx, b, &snap)?;
    }
    let mut conn = ctx.conn()?;
    let tx = conn.transaction()?;
    let insert = "INSERT INTO save_branches (id, game_id, name, snapshot_id, active, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    if current.is_none() {
        tx.execute(insert, params![uuid::Uuid::new_v4().to_string(), game_id, FIRST, snap, false, now()])?;
    }
    tx.execute("UPDATE save_branches SET active = 0 WHERE game_id = ?1", [game_id])?;
    tx.execute(insert, params![uuid::Uuid::new_v4().to_string(), game_id, name, snap, true, now()])?;
    tx.commit()?;
    drop(conn);
    list(ctx, game_id)
}

/// Put the current saves aside and bring another playthrough into the save folder.
/// If anything fails, the current playthrough stays active and its saves stay put.
pub fn switch(ctx: &Ctx, id: &str) -> AppResult<Vec<Branch>> {
    let to = get(ctx, id)?;
    if to.active {
        return list(ctx, &to.game_id);
    }
    let snap = to.snapshot_id.as_deref().ok_or_else(|| AppError::Msg("That playthrough has no saves".into()))?;
    let all = list(ctx, &to.game_id)?;
    if let Some(cur) = all.iter().find(|b| b.active) {
        if let Some(aside) = put_aside(ctx, &to.game_id, &cur.name)? {
            point(ctx, cur, &aside)?;
        }
    }
    backup::restore(ctx, snap, false)?;
    let mut conn = ctx.conn()?;
    let tx = conn.transaction()?;
    tx.execute("UPDATE save_branches SET active = 0 WHERE game_id = ?1", [&to.game_id])?;
    tx.execute("UPDATE save_branches SET active = 1, updated_at = ?2 WHERE id = ?1", params![id, now()])?;
    tx.commit()?;
    drop(conn);
    list(ctx, &to.game_id)
}

pub fn rename(ctx: &Ctx, id: &str, name: &str) -> AppResult<Vec<Branch>> {
    let b = get(ctx, id)?;
    let name = clean(name)?;
    taken(&list(ctx, &b.game_id)?, &name, id)?;
    ctx.conn()?.execute("UPDATE save_branches SET name = ?2 WHERE id = ?1", [id, &name])?;
    list(ctx, &b.game_id)
}

/// Forget a playthrough. Its snapshot stays in the timeline as a kept backup.
pub fn delete(ctx: &Ctx, id: &str) -> AppResult<Vec<Branch>> {
    let b = get(ctx, id)?;
    if b.active && list(ctx, &b.game_id)?.len() > 1 {
        return Err(AppError::Msg("Switch to another playthrough before deleting this one".into()));
    }
    ctx.conn()?.execute("DELETE FROM save_branches WHERE id = ?1", [id])?;
    list(ctx, &b.game_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::tests::{ctx, env, Env};
    use std::fs;

    fn save(e: &Env, v: &str) {
        fs::write(e.save.join("Farm_1/Farm_1"), v).unwrap();
    }
    fn live(e: &Env) -> String {
        fs::read_to_string(e.save.join("Farm_1/Farm_1")).unwrap()
    }
    fn named(all: &[Branch], n: &str) -> Branch {
        all.iter().find(|b| b.name == n).unwrap().clone()
    }

    #[test]
    fn playthroughs_switch_without_losing_anything() {
        let e = env();
        let c = ctx(&e); // keeps only 3 regular snapshots
        let all = create(&c, &e.game_id, "Evil run").unwrap();
        assert_eq!(all.iter().map(|b| (b.name.as_str(), b.active)).collect::<Vec<_>>(), [("Evil run", true), ("Main", false)]);
        assert_eq!(live(&e), "farm data v1", "a new playthrough starts from the current saves");

        save(&e, "evil data 1");
        let all = switch(&c, &named(&all, "Main").id).unwrap();
        assert_eq!(live(&e), "farm data v1");
        assert!(named(&all, "Main").active);

        // Retention can't remove a playthrough that is put aside.
        for i in 0..6 {
            save(&e, &format!("main data {i}"));
            backup::backup(&c, BackupRequest { game_id: &e.game_id, kind: "auto", tag: None, force: false }).unwrap();
        }
        let evil = named(&all, "Evil run");
        backup::set_tag(&c.conn().unwrap(), evil.snapshot_id.as_deref().unwrap(), None).unwrap();
        save(&e, "main data 9");
        backup::backup(&c, BackupRequest { game_id: &e.game_id, kind: "auto", tag: None, force: false }).unwrap();
        assert!(backup::delete_snapshot(&c, evil.snapshot_id.as_deref().unwrap()).is_err());

        let all = switch(&c, &evil.id).unwrap();
        assert_eq!(live(&e), "evil data 1");
        switch(&c, &named(&all, "Main").id).unwrap();
        assert_eq!(live(&e), "main data 9");
        assert_eq!(fs::read(&e.config).unwrap(), b"fullscreen=1");
    }

    #[test]
    fn a_failed_switch_changes_nothing() {
        let e = env();
        let c = ctx(&e);
        let all = create(&c, &e.game_id, "Second").unwrap();
        save(&e, "second data");
        // The stored copy of Main is gone.
        let main = named(&all, "Main");
        fs::remove_dir_all(e.root.join("vault/games").join(&e.game_id).join(main.snapshot_id.as_deref().unwrap())).unwrap();
        assert!(switch(&c, &main.id).is_err());
        assert_eq!(live(&e), "second data");
        assert!(named(&list(&c, &e.game_id).unwrap(), "Second").active);
    }

    #[test]
    fn suspicious_saves_never_replace_a_playthrough() {
        let e = env();
        let c = ctx(&e);
        let all = create(&c, &e.game_id, "Second").unwrap();
        save(&e, ""); // zero bytes: a classic corrupted save
        assert!(switch(&c, &named(&all, "Main").id).is_err());
        assert_eq!(live(&e), "");
    }

    #[test]
    fn names_and_deletion() {
        let e = env();
        let c = ctx(&e);
        assert!(create(&c, &e.game_id, "main").is_err());
        let all = create(&c, &e.game_id, " Co-op  ").unwrap();
        assert!(create(&c, &e.game_id, "CO-OP").is_err());
        assert!(delete(&c, &named(&all, "Co-op").id).is_err(), "active");
        let snap = named(&all, "Main").snapshot_id.unwrap();
        let all = delete(&c, &named(&all, "Main").id).unwrap();
        assert!(backup::get_snapshot(&c.conn().unwrap(), &snap).unwrap().tag.is_some());
        assert!(delete(&c, &all[0].id).unwrap().is_empty());
        fs::remove_dir_all(&e.save).unwrap();
        assert!(create(&c, &e.game_id, "Empty").is_err());
    }
}
