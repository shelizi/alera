use alera_core::runtime::{Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID};
use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::cli::{WorkspaceKindArg, WorkspaceRegisterArgs};

pub fn from_args(args: WorkspaceRegisterArgs) -> Workspace {
    let now = Utc::now();
    Workspace {
        id: args.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        instance_id: args
            .instance_id
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        host_id: args.host_id.unwrap_or_else(|| LOCAL_HOST_ID.to_string()),
        project_id: args.project_id,
        name: args.name,
        branch: args.branch,
        path: args.path,
        created_at: now,
        updated_at: now,
        kind: match args.kind {
            WorkspaceKindArg::Main => WorkspaceKind::Main,
            WorkspaceKindArg::Linked => WorkspaceKind::Linked,
        },
        status: WorkspaceStatus::Active,
        source_branch: args.source_branch,
        reuses_existing_branch: args.reuses_existing_branch,
        is_pinned: false,
        tag_ids: Vec::new(),
        tag_names: Vec::new(),
        parent_workspace_id: None,
        section_id: None,
        child_count: 0,
        archived_at: None,
    }
}

/// What `terminal workspaces` prints for the answer of the Host. The desktop
/// gives the same rows this shape when it asks over its open connection.
pub(crate) fn listed_workspaces(rows: Value) -> anyhow::Result<Value> {
    match rows {
        Value::Array(items) if items.len() <= 256 => Ok(json!({ "items": items })),
        _ => Err(anyhow::anyhow!(
            "Host workspace list is malformed or exceeds the 256 item limit"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_prints_the_rows_the_host_answers() {
        let data: Value =
            serde_json::from_str(include_str!("../tests/fixtures/polled_host_reads.json")).unwrap();
        let host = &data["workspaces"]["host"];
        // The fixture has exactly the fields a real answer of the Host has.
        let rows: Vec<Workspace> = serde_json::from_value(host.clone()).unwrap();
        assert_eq!(&serde_json::to_value(&rows).unwrap(), host);
        assert_eq!(
            listed_workspaces(host.clone()).unwrap(),
            data["workspaces"]["cli"]
        );
        assert!(listed_workspaces(json!({"items": []})).is_err());
        assert!(listed_workspaces(json!(vec![Value::Null; 257])).is_err());
    }
}
