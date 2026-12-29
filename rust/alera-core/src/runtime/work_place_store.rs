//! The folder an Agent really works in. Many Agents change files in another
//! worktree than the one their Terminal was opened in.
use super::RuntimeStore;
use anyhow::Result;
use std::collections::HashMap;

pub(super) const WORK_PLACE_TABLE: &str = "CREATE TABLE IF NOT EXISTS botWorkPlaces (
    assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
    path TEXT NOT NULL
);";

impl RuntimeStore {
    pub async fn note_work_place(&self, assignment: &str, path: &str) -> Result<()> {
        sqlx::query("INSERT INTO botWorkPlaces(assignmentId,path) SELECT id,? FROM botAssignments WHERE id=? ON CONFLICT(assignmentId) DO UPDATE SET path=excluded.path")
            .bind(path)
            .bind(assignment)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    pub async fn work_places(&self, assignments: &[&str]) -> Result<HashMap<String, String>> {
        if assignments.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT assignmentId,path FROM botWorkPlaces WHERE assignmentId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(assignments)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }
}
