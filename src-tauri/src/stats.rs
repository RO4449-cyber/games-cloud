//! Play history for the Stats page. Grouping into days happens in the UI, which
//! knows the user's time zone.

use rusqlite::Connection;
use serde::Serialize;

use crate::error::AppResult;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaySpan {
    pub game_id: String,
    pub started_at: String,
    pub ended_at: String,
}

/// Every finished session whose length is known, oldest first.
pub fn history(conn: &Connection) -> AppResult<Vec<PlaySpan>> {
    let mut stmt = conn.prepare(
        "SELECT game_id, started_at, ended_at FROM play_sessions
         WHERE tracked = 1 AND ended_at IS NOT NULL AND ended_at > started_at ORDER BY started_at",
    )?;
    let rows = stmt.query_map([], |r| Ok(PlaySpan { game_id: r.get(0)?, started_at: r.get(1)?, ended_at: r.get(2)? }))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
