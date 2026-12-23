//! Playtime Steam already recorded, read from its own files on this computer. No API key,
//! no network. `userdata/<account>/config/localconfig.vdf` holds the minutes played and the
//! last time played for every game of one account.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, Connection};

use crate::error::AppResult;
use crate::stores::{parse_vdf, Vdf};

/// Steam ID 64 = this + the account number that names the `userdata` folder.
const ID64_BASE: u64 = 76_561_197_960_265_728;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Played {
    pub seconds: i64,
    pub last_played: Option<String>,
}

fn entries(v: &Vdf) -> &[(String, Vdf)] {
    match v {
        Vdf::Obj(items) => items,
        Vdf::Str(_) => &[],
    }
}

fn read_lossy(path: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
}

/// The account that signed in to Steam last. Several people can share a computer, and
/// their hours must never be added together.
fn current_account(steam_root: &Path) -> Option<u64> {
    let v = parse_vdf(&read_lossy(&steam_root.join("config/loginusers.vdf"))?);
    entries(v.get("users")?)
        .iter()
        .filter_map(|(id, u)| {
            let account = id.parse::<u64>().ok()?.checked_sub(ID64_BASE)?;
            let recent = u.str("MostRecent") == Some("1");
            let at = u.str("Timestamp").and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
            Some((recent, at, account))
        })
        .max()
        .map(|(_, _, account)| account)
}

/// App ID → playtime for the current account. None when Steam or its files aren't there.
pub fn read(steam_root: &Path) -> Option<HashMap<String, Played>> {
    let account = current_account(steam_root)?;
    let v = parse_vdf(&read_lossy(&steam_root.join(format!("userdata/{account}/config/localconfig.vdf")))?);
    let apps = v.get("UserLocalConfigStore")?.get("Software")?.get("Valve")?.get("Steam")?.get("apps")?;
    Some(
        entries(apps)
            .iter()
            .map(|(id, a)| {
                let num = |k| a.str(k).and_then(|s| s.parse::<i64>().ok()).filter(|n| *n > 0);
                let last_played = num("LastPlayed").and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.to_rfc3339());
                (id.clone(), Played { seconds: num("Playtime").unwrap_or(0).saturating_mul(60), last_played })
            })
            .collect(),
    )
}

/// Store what Steam reports next to our own count (see `games::COLS` for how they combine).
/// Games Steam has nothing for go back to our own count. Returns how many games changed.
pub fn apply(conn: &Connection, played: &HashMap<String, Played>) -> AppResult<usize> {
    let games: Vec<(String, Option<String>)> = conn
        .prepare("SELECT id, COALESCE(steam_app_id, CASE WHEN source = 'steam' THEN store_id END) FROM games")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut changed = 0;
    for (id, app) in games {
        let p = app.and_then(|a| played.get(&a)).cloned().unwrap_or_default();
        // Steam's number already covers everything played so far, so only sessions after it count on top.
        changed += conn.execute(
            "UPDATE games SET
                steam_own_base = CASE WHEN steam_seconds <> ?2 THEN playtime_seconds ELSE steam_own_base END,
                steam_seconds = ?2, steam_last_played = ?3
             WHERE id = ?1 AND (steam_seconds <> ?2 OR steam_last_played IS NOT ?3)",
            params![id, p.seconds, p.last_played],
        )?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games;

    fn steam(root: &Path, users: &str) {
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::write(root.join("config/loginusers.vdf"), format!("\"users\"\n{{\n{users}\n}}")).unwrap();
        for (acct, mins) in [(11, 120), (22, 9000)] {
            let dir = root.join(format!("userdata/{acct}/config"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("localconfig.vdf"),
                format!(r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{
                    "413150" {{ "LastPlayed" "1789820211" "cloud" {{ "x" "y" }} "Playtime" "{mins}" }}
                    "7" {{ "LastPlayed" "0" }} }} }} }} }} }}"#),
            )
            .unwrap();
        }
    }

    fn user(acct: u64, extra: &str) -> String {
        format!("\"{}\" {{ \"AccountName\" \"x\" {extra} }}", ID64_BASE + acct)
    }

    #[test]
    fn reads_only_the_account_that_signed_in_last() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(read(tmp.path()).is_none());
        steam(tmp.path(), &(user(11, r#""timestamp" "200""#) + &user(22, r#""timestamp" "100""#)));
        let p = read(tmp.path()).unwrap();
        assert_eq!(p["413150"], Played { seconds: 7200, last_played: Some("2026-09-19T12:16:51+00:00".into()) });
        assert_eq!(p["7"], Played::default());
        steam(tmp.path(), &(user(11, r#""Timestamp" "200" "MostRecent" "0""#) + &user(22, r#""Timestamp" "100" "MostRecent" "1""#)));
        assert_eq!(read(tmp.path()).unwrap()["413150"].seconds, 540_000);
    }

    #[test]
    fn combines_with_our_own_sessions_without_counting_twice() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        let g = games::add(&conn, serde_json::from_value(serde_json::json!({ "name": "Stardew", "source": "steam", "steamAppId": "413150" })).unwrap()).unwrap();
        let play = |secs| {
            let s = games::start_session(&conn, &g.id, true, None).unwrap();
            games::end_session(&conn, &s, &g.id, Some(secs), Some(0), false).unwrap();
        };
        let total = || games::get(&conn, &g.id).unwrap().playtime_seconds;
        let steam = |secs| HashMap::from([("413150".to_string(), Played { seconds: secs, last_played: Some("2026-01-01T00:00:00+00:00".into()) })]);

        assert_eq!(apply(&conn, &steam(6000)).unwrap(), 1);
        assert_eq!(apply(&conn, &steam(6000)).unwrap(), 0, "nothing new");
        assert_eq!((total(), games::get(&conn, &g.id).unwrap().last_played_at.unwrap().as_str()), (6000, "2026-01-01T00:00:00+00:00"));
        play(1800);
        assert_eq!(total(), 7800, "our session counts right away");
        apply(&conn, &steam(7800)).unwrap();
        assert_eq!(total(), 7800, "Steam catching up doesn't add it again");
        assert!(games::get(&conn, &g.id).unwrap().last_played_at.unwrap().as_str() > "2026-06");
        // Off, or another account signed in: back to what this app counted itself.
        apply(&conn, &HashMap::new()).unwrap();
        assert_eq!(total(), 1800);
        // Steam knows less than we do (played outside Steam).
        apply(&conn, &steam(60)).unwrap();
        assert_eq!(total(), 1800);
    }
}
