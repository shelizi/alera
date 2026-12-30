use alera_core::runtime::{
    AutomationActor, AutomationDefinition, AutomationImportBundle, RuntimeStore,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};

use super::ServerActor;

pub(super) struct AutomationTemplateRequestHandler<'a> {
    runtime_store: &'a RuntimeStore,
}

impl<'a> AutomationTemplateRequestHandler<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self { runtime_store }
    }

    pub(super) async fn execute(&self, payload: &Value) -> HostResult<Value> {
        if let Some(value) = payload.get("template") {
            let template = serde_json::from_value(value.clone()).map_err(|error| {
                HostError::format(format!("invalid automation template: {error}"))
            })?;
            let saved = self
                .runtime_store
                .upsert_automation_template(template)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
            return serde_json::to_value(saved)
                .map_err(|error| HostError::state(error.to_string()));
        }
        Ok(json!({
            "items": self.runtime_store.list_automation_templates().await.map_err(|error| HostError::state(error.to_string()))?,
        }))
    }
}

pub(super) struct AutomationTagRequestHandler<'a> {
    runtime_store: &'a RuntimeStore,
}

impl<'a> AutomationTagRequestHandler<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self { runtime_store }
    }

    pub(super) async fn upsert(&self, value: &Value) -> HostResult<Value> {
        let tag = serde_json::from_value(value.clone())
            .map_err(|error| HostError::format(format!("invalid automation tag: {error}")))?;
        let saved = self
            .runtime_store
            .upsert_automation_tag(tag)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        serde_json::to_value(saved).map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn list(&self) -> HostResult<Value> {
        Ok(json!({
            "items": self.runtime_store.list_automation_tags().await.map_err(|error| HostError::state(error.to_string()))?,
        }))
    }

    pub(super) async fn find_automation(
        &self,
        automation_id: &str,
    ) -> HostResult<Option<AutomationDefinition>> {
        self.runtime_store
            .find_automation(automation_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn set_tags(&self, automation_id: &str, tag_ids: &[String]) -> HostResult<()> {
        self.runtime_store
            .set_automation_tags(automation_id, tag_ids)
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }
}

pub(super) struct AutomationCatalogTransferHandler<'a> {
    runtime_store: &'a RuntimeStore,
}

pub(super) struct AutomationCatalogImportOutcome {
    pub(super) value: Value,
    pub(super) automations_active: bool,
}

impl<'a> AutomationCatalogTransferHandler<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self { runtime_store }
    }

    pub(super) async fn export(&self, actor: AutomationActor) -> HostResult<Value> {
        let bundle = self
            .runtime_store
            .export_automation_catalog()
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.runtime_store
            .insert_automation_audit_event(
                None,
                None,
                "export",
                actor,
                None,
                json!({ "schemaVersion": bundle.schema_version }),
            )
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        serde_json::to_value(bundle).map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn import(
        &self,
        payload: &Value,
        actor: AutomationActor,
    ) -> HostResult<AutomationCatalogImportOutcome> {
        let bundle_value = payload
            .get("bundle")
            .cloned()
            .unwrap_or_else(|| payload.clone());
        let remap = payload.get("remap").cloned().unwrap_or_else(|| json!({}));
        let remap: BTreeMap<String, String> = serde_json::from_value(remap)
            .map_err(|error| HostError::format(format!("invalid automation remap: {error}")))?;
        let portable_keys=alera_core::runtime::portable_automation_remap_keys(&bundle_value)
            .map_err(|error|HostError::format(error.to_string()))?;
        let bundle_value = normalize_portable_import(bundle_value, &remap)?;
        // Portable mappings are already local IDs. Use an independent identity
        // map, never the source-key map: a destination can equal another source
        // key and must not be remapped to that key's unrelated destination.
        let store_remap=if let Some(keys)=portable_keys {
            let mut identities=BTreeMap::new();
            for key in keys {
                let id=remap_value(&remap,&key,"target")?;
                identities.insert(id.clone(),id);
            }
            identities
        }else{remap.clone()};
        let bundle: AutomationImportBundle = serde_json::from_value(bundle_value)
            .map_err(|error| HostError::format(format!("invalid automation catalog: {error}")))?;
        let imported = self
            .runtime_store
            .import_automation_catalog(bundle, &store_remap, actor.clone())
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.runtime_store
            .insert_automation_audit_event(
                None,
                None,
                "import",
                actor,
                None,
                json!({ "count": imported.len(), "remap": remap }),
            )
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        let automations_active = self
            .runtime_store
            .has_active_automations()
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        Ok(AutomationCatalogImportOutcome {
            value: json!({"items": imported}),
            automations_active,
        })
    }
}

impl ServerActor {
    pub(super) async fn automation_templates_request(&self, payload: &Value) -> HostResult<Value> {
        AutomationTemplateRequestHandler::new(&self.runtime_store)
            .execute(payload)
            .await
    }

    pub(super) async fn automation_tags_request(
        &self,
        client_id: u64,
        payload: &Value,
        actor: AutomationActor,
    ) -> HostResult<Value> {
        let handler = AutomationTagRequestHandler::new(&self.runtime_store);
        if let Some(value) = payload.get("tag") {
            return handler.upsert(value).await;
        }
        if let (Some(automation_id), Some(tag_ids)) = (
            payload.get("automationId").and_then(Value::as_str),
            payload.get("tagIds").and_then(Value::as_array),
        ) {
            let actor = self.resolve_policy_actor(client_id, payload, actor).await?;
            let definition = handler
                .find_automation(automation_id)
                .await?
                .ok_or_else(|| {
                    HostError::state(format!("automation not found: {automation_id}"))
                })?;
            self.ensure_agent_policy(&definition, &actor, false).await?;
            let tag_ids = tag_ids
                .iter()
                .map(|value| value.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| HostError::format("automation tag ids must be strings"))?;
            handler.set_tags(automation_id, &tag_ids).await?;
            return Ok(json!({"automationId": automation_id, "tagIds": tag_ids}));
        }
        handler.list().await
    }

    pub(super) async fn automation_export_request(
        &self,
        actor: AutomationActor,
    ) -> HostResult<Value> {
        AutomationCatalogTransferHandler::new(&self.runtime_store)
            .export(actor)
            .await
    }

    pub(super) async fn automation_import_request(
        &mut self,
        payload: &Value,
        actor: AutomationActor,
    ) -> HostResult<Value> {
        let outcome = AutomationCatalogTransferHandler::new(&self.runtime_store)
            .import(payload, actor)
            .await?;
        self.automations_active = outcome.automations_active;
        self.automation_wake.notify_one();
        self.broadcast_authenticated(crate::terminal_host::protocol::event(
            "automationsChanged",
            json!({}),
        ));
        Ok(outcome.value)
    }
}

fn normalize_portable_import(
    mut bundle: Value,
    remap: &std::collections::BTreeMap<String, String>,
) -> HostResult<Value> {
    let tag_ids = normalize_portable_tags(&mut bundle)?;
    if let Some(definitions) = bundle.get_mut("definitions").and_then(Value::as_array_mut) {
        for definition in definitions {
            let Some(object) = definition.as_object_mut() else {
                return Err(HostError::format("automation definition must be an object"));
            };
            if let Some(project_key) = object
                .remove("projectKey")
                .and_then(|value| value.as_str().map(str::to_string))
            {
                object.insert(
                    "projectId".to_string(),
                    Value::String(remap_value(remap, &project_key, "project")?),
                );
            }
            if let Some(tag_keys) = object.remove("tagKeys") {
                object.insert(
                    "tagIds".to_string(),
                    Value::Array(
                        tag_keys
                            .as_array()
                            .ok_or_else(|| {
                                HostError::format("automation tagKeys must be an array")
                            })?
                            .iter()
                            .map(|value| {
                                let key = value.as_str().ok_or_else(|| {
                                    HostError::format("automation tagKeys must contain strings")
                                })?;
                                tag_ids.get(key).cloned().ok_or_else(|| {
                                    HostError::format(format!(
                                        "import requires a local remap for tag: {key}"
                                    ))
                                })
                            })
                            .collect::<HostResult<Vec<_>>>()?
                            .into_iter()
                            .map(Value::String)
                            .collect(),
                    ),
                );
            }
            let Some(target) = object.get_mut("target").and_then(Value::as_object_mut) else {
                continue;
            };
            let Some((kind, details)) = target.iter_mut().next() else {
                continue;
            };
            let Some(details) = details.as_object_mut() else {
                continue;
            };
            let workspace_key = details
                .remove("workspaceKey")
                .and_then(|value| value.as_str().map(str::to_string));
            let source_workspace_key = details
                .remove("sourceWorkspaceKey")
                .and_then(|value| value.as_str().map(str::to_string));
            let tab_key = details
                .remove("tabKey")
                .and_then(|value| value.as_str().map(str::to_string));
            let profile_key = details
                .remove("profileKey")
                .and_then(|value| value.as_str().map(str::to_string));
            let conversation_key = details
                .remove("conversationKey")
                .and_then(|value| value.as_str().map(str::to_string));
            // Legacy portable exports could retain snake_case identities. If a
            // portable key is present, discard both spellings before remapping.
            for (present, fields) in [
                (workspace_key.is_some(), ["workspaceId","workspace_id"]),
                (source_workspace_key.is_some(), ["sourceWorkspaceId","source_workspace_id"]),
                (tab_key.is_some(), ["tabId","tab_id"]),
                (profile_key.is_some(), ["agentProfileId","agent_profile_id"]),
                (conversation_key.is_some(), ["conversationId","conversation_id"]),
            ] {
                if present { for field in fields { details.remove(field); } }
            }
            match kind.as_str() {
                "existingTab" => {
                    if let Some(workspace_key) = workspace_key {
                        details.insert(
                            "workspaceId".to_string(),
                            Value::String(remap_value(remap, &workspace_key, "workspace")?),
                        );
                    }
                    if let Some(tab_key) = tab_key {
                        details.insert(
                            "tabId".to_string(),
                            Value::String(remap_value(remap, &tab_key, "tab")?),
                        );
                    }
                    if let Some(conversation_key) = conversation_key {
                        details.insert(
                            "conversationId".to_string(),
                            Value::String(remap_value(remap, &conversation_key, "conversation")?),
                        );
                    }
                }
                "freshTab" => {
                    if let Some(workspace_key) = workspace_key {
                        details.insert(
                            "workspaceId".to_string(),
                            Value::String(remap_value(remap, &workspace_key, "workspace")?),
                        );
                    }
                    if let Some(profile_key) = profile_key {
                        details.insert(
                            "agentProfileId".to_string(),
                            Value::String(remap_value(remap, &profile_key, "profile")?),
                        );
                    }
                }
                "managedWorkspace" => {
                    if let Some(workspace_key) = source_workspace_key {
                        details.insert(
                            "sourceWorkspaceId".to_string(),
                            Value::String(remap_value(remap, &workspace_key, "workspace")?),
                        );
                    }
                    if let Some(profile_key) = profile_key {
                        details.insert(
                            "agentProfileId".to_string(),
                            Value::String(remap_value(remap, &profile_key, "profile")?),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(templates) = bundle.get_mut("templates").and_then(Value::as_array_mut) {
        for template in templates {
            let object = template
                .as_object_mut()
                .ok_or_else(|| HostError::format("automation template must be an object"))?;
            object
                .entry("id")
                .or_insert_with(|| Value::String(Uuid::new_v4().to_string()));
            object
                .entry("createdBy")
                .or_insert_with(|| json!({"kind": "humanDesktop"}));
            if let Some(project_key) = object
                .remove("projectKey")
                .and_then(|value| value.as_str().map(str::to_string))
            {
                object.insert(
                    "projectId".to_string(),
                    Value::String(remap_value(remap, &project_key, "project")?),
                );
            }
            if let Some(tag_keys) = object.remove("tagKeys") {
                object.insert(
                    "tagIds".to_string(),
                    Value::Array(
                        tag_keys
                            .as_array()
                            .ok_or_else(|| {
                                HostError::format("automation tagKeys must be an array")
                            })?
                            .iter()
                            .map(|value| {
                                let key = value.as_str().ok_or_else(|| {
                                    HostError::format("automation tagKeys must contain strings")
                                })?;
                                tag_ids.get(key).cloned().ok_or_else(|| {
                                    HostError::format(format!(
                                        "import requires a local remap for tag: {key}"
                                    ))
                                })
                            })
                            .collect::<HostResult<Vec<_>>>()?
                            .into_iter()
                            .map(Value::String)
                            .collect(),
                    ),
                );
            }
        }
    }
    Ok(bundle)
}

fn normalize_portable_tags(bundle: &mut Value) -> HostResult<BTreeMap<String, String>> {
    let mut tag_ids = BTreeMap::new();
    let Some(tags) = bundle.get_mut("tags").and_then(Value::as_array_mut) else {
        return Ok(tag_ids);
    };
    for tag in tags {
        let object = tag
            .as_object_mut()
            .ok_or_else(|| HostError::format("automation tag must be an object"))?;
        let source_id = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let key = object
            .remove("tagKey")
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| source_id.clone());
        object.insert("id".to_string(), Value::String(source_id.clone()));
        tag_ids.insert(key, source_id.clone());
        tag_ids.insert(source_id.clone(), source_id);
    }
    Ok(tag_ids)
}

fn remap_value(
    remap: &std::collections::BTreeMap<String, String>,
    key: &str,
    kind: &str,
) -> HostResult<String> {
    remap
        .get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            HostError::format(format!("import requires a local remap for {kind}: {key}"))
        })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use alera_core::runtime::{AutomationActor, AutomationActorKind, RuntimeStore};
    use chrono::Utc;

    use super::{
        normalize_portable_import, AutomationCatalogTransferHandler, AutomationTagRequestHandler,
        AutomationTemplateRequestHandler,
    };
    use serde_json::json;

    #[tokio::test]
    async fn automation_templates_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let handler = AutomationTemplateRequestHandler::new(&store);
        let now = Utc::now().to_rfc3339();

        let saved = handler
            .execute(&json!({"template": {
                "id": "template",
                "name": "Review",
                "promptTemplate": "Review this change",
                "createdBy": {"kind": "localCli"},
                "createdAt": now,
                "updatedAt": now
            }}))
            .await
            .unwrap();
        assert_eq!(saved["name"], "Review");

        let listed = handler.execute(&json!({})).await.unwrap();
        assert_eq!(listed["items"].as_array().unwrap().len(), 1);
        assert_eq!(listed["items"][0]["id"], "template");
    }

    #[tokio::test]
    async fn automation_tags_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let handler = AutomationTagRequestHandler::new(&store);
        let now = Utc::now().to_rfc3339();

        let saved = handler
            .upsert(&json!({
                "id": "tag",
                "name": "Review",
                "createdAt": now
            }))
            .await
            .unwrap();
        assert_eq!(saved["name"], "Review");

        let listed = handler.list().await.unwrap();
        assert_eq!(listed["items"].as_array().unwrap().len(), 1);
        assert_eq!(listed["items"][0]["id"], "tag");
    }

    #[tokio::test]
    async fn automation_catalog_transfer_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let handler = AutomationCatalogTransferHandler::new(&store);
        let actor = AutomationActor {
            kind: AutomationActorKind::LocalCli,
            id: None,
            label: None,
        };

        let exported = handler.export(actor.clone()).await.unwrap();
        assert_eq!(exported["schemaVersion"], "1");
        assert_eq!(exported["definitions"], json!([]));

        let imported = handler
            .import(
                &json!({
                    "bundle": {
                        "schemaVersion": "1",
                        "definitions": []
                    },
                    "remap": {}
                }),
                actor,
            )
            .await
            .unwrap();
        assert_eq!(imported.value["items"], json!([]));
        assert!(!imported.automations_active);
    }

    #[tokio::test]
    async fn portable_import_resolves_colliding_source_and_destination_once() {
        let dir=tempfile::tempdir().unwrap();
        let store=RuntimeStore::open_for_test(dir.path()).await.unwrap();
        // The store refuses an automation whose profile does not exist here.
        let now=Utc::now();
        store.upsert_agent_profile(serde_json::from_value(json!({
            "id":"local-profile","name":"Local","agentType":"codex","command":"codex",
            "createdAt":now,"updatedAt":now
        })).unwrap(),None).await.unwrap();
        let handler=AutomationCatalogTransferHandler::new(&store);
        let actor=AutomationActor{kind:AutomationActorKind::LocalCli,id:None,label:None};
        let bundle=json!({"schemaVersion":"1","definitions":[{
            "id":"source-definition","slug":"source","name":"Fixture","promptTemplate":"Review",
            "schedule":{"recurring":{"cron":"0 9 * * 1-5","timezone":"UTC"}},
            "target":{"freshTab":{"workspaceKey":"target-0-workspace","profileKey":"target-0-profile",
                "workspace_id":"old-workspace","agent_profile_id":"old-profile"}},
            "state":"active","revision":5,"approvedRevision":5,
            "createdBy":{"kind":"localCli"},"modifiedBy":{"kind":"localCli"},
            "createdAt":"2026-12-01T00:00:00Z","updatedAt":"2026-12-01T00:00:00Z"
        }]});
        let imported=handler.import(&json!({"bundle":bundle,"remap":{
            "target-0-workspace":"target-0-profile","target-0-profile":"local-profile"
        }}),actor).await.unwrap();
        let item=&imported.value["items"][0];
        assert_eq!(item["target"]["freshTab"]["workspace_id"],"target-0-profile");
        assert_eq!(item["target"]["freshTab"]["agent_profile_id"],"local-profile");
        assert_eq!(item["state"],"draft");
        assert!(item["approvedRevision"].is_null());
        assert!(!imported.automations_active);
    }

    #[test]
    fn portable_import_requires_explicit_target_remaps() {
        let bundle = json!({
            "schemaVersion": "1",
            "definitions": [{
                "projectKey": "project-0",
                "target": {"freshTab": {
                    "workspaceKey": "target-0-workspace",
                    "profileKey": "target-0-profile"
                }}
            }]
        });
        let remap = BTreeMap::from([
            ("project-0".into(), "project".into()),
            ("target-0-workspace".into(), "workspace".into()),
            ("target-0-profile".into(), "profile".into()),
        ]);
        let missing_remaps = bundle.clone();
        let normalized = normalize_portable_import(bundle, &remap).unwrap();
        assert_eq!(normalized["definitions"][0]["projectId"], "project");
        assert_eq!(
            normalized["definitions"][0]["target"]["freshTab"]["workspaceId"],
            "workspace"
        );
        assert!(normalize_portable_import(missing_remaps, &BTreeMap::new()).is_err());
    }

    #[test]
    fn portable_import_rehydrates_project_and_tag_keys_without_local_ids() {
        let bundle = json!({
            "schemaVersion": "1",
            "definitions": [{
                "projectKey": "project-0",
                "tagKeys": ["tag-0"],
                "target": {"freshTab": {
                    "workspaceKey": "target-0-workspace",
                    "profileKey": "target-0-profile"
                }}
            }],
            "templates": [{
                "name": "review",
                "projectKey": "project-0",
                "tagKeys": ["tag-0"]
            }],
            "tags": [{
                "tagKey": "tag-0",
                "name": "review",
                "createdAt": "2026-08-03T00:00:00Z"
            }]
        });
        let remap = BTreeMap::from([
            ("project-0".into(), "project".into()),
            ("target-0-workspace".into(), "workspace".into()),
            ("target-0-profile".into(), "profile".into()),
        ]);
        let normalized = normalize_portable_import(bundle, &remap).unwrap();
        let tag_id = normalized["tags"][0]["id"].as_str().unwrap();
        assert!(!tag_id.is_empty());
        assert_eq!(normalized["definitions"][0]["tagIds"][0], tag_id);
        assert_eq!(normalized["templates"][0]["tagIds"][0], tag_id);
        assert_eq!(normalized["templates"][0]["projectId"], "project");
        assert!(normalized["definitions"][0].get("tagKeys").is_none());
    }
}
