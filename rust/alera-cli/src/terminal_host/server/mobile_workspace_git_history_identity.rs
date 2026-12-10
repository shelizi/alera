//! Encode the legacy history roots identity without building a second JSON
//! tree for all branch references. The small object preserves serde_json's
//! current Map ordering (including preserve_order feature unification).
use super::{MobileGitBranchScope, MobileGitHistoryPage, MobileGitBranchRef};
use crate::terminal_host::host_error::{HostError, HostResult};
use git2::Oid;
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, Map, json};
use sha2::{Digest, Sha256};
use std::io::{self, BufWriter, Write};
use std::path::Path;

type RefRow<'a> = (bool, &'a str, String);

struct RootsIdentity<'a> {
    fields: &'a Map<String, Value>,
    refs: &'a [RefRow<'a>],
}

impl Serialize for RootsIdentity<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.fields.len()))?;
        for (key, value) in self.fields {
            if key == "refs" {
                map.serialize_entry(key, self.refs)?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

struct DigestSink<'a>(&'a mut Sha256);

impl Write for DigestSink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn needs_optional_favorites(scope: MobileGitBranchScope, page: &MobileGitHistoryPage) -> bool {
    page.enabled
        && matches!(scope, MobileGitBranchScope::All | MobileGitBranchScope::Local)
        && page.selected_tag.is_none()
        && page.selected_branch.as_ref().is_none_or(|branch| !branch.remote)
}

fn fields(root: &Path, scope: MobileGitBranchScope, head: Option<Oid>, page: &MobileGitHistoryPage) -> Map<String, Value> {
    // Do not change the legacy insertion order: the same code must work with
    // both sorted serde_json maps and insertion-ordered maps.
    let Value::Object(fields) = json!({
        "root":root.to_string_lossy(), "scope":scope.as_str(), "head":head.map(|oid| oid.to_string()),
        "selectedBranch":page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
        "selectedTag":page.selected_tag,
        "refs":null,
    }) else { unreachable!("identity is an object") };
    fields
}

fn rows<'a>(selected: &[&'a MobileGitBranchRef]) -> Vec<RefRow<'a>> {
    selected.iter().map(|reference| (reference.remote, reference.name.as_str(), reference.oid.to_string())).collect()
}

/// Add refs and paging metadata, returning exactly the legacy root digest
/// state. Ref OID text is formatted once and moved into the response.
pub(super) fn populate(
    response: &mut Value,
    root: &Path,
    scope: MobileGitBranchScope,
    head: Option<Oid>,
    selected: &[&MobileGitBranchRef],
    favorites: &std::collections::HashSet<&str>,
    page: &MobileGitHistoryPage,
) -> HostResult<Sha256> {
    let rows = rows(selected);
    let mut fingerprint = Sha256::new();
    if page.enabled {
        let mut fields = fields(root, scope, head, page);
        {
            let mut writer = BufWriter::with_capacity(4096, DigestSink(&mut fingerprint));
            serde_json::to_writer(&mut writer, &RootsIdentity { fields: &fields, refs: &rows })
                .map_err(|error| HostError::state(error.to_string()))?;
            writer.flush().map_err(|error| HostError::state(error.to_string()))?;
        }
        response["paged"] = json!(true);
        response["selectedBranch"] = fields.remove("selectedBranch").unwrap_or(Value::Null);
        if page.selected_tag.is_some() {
            response["selectedTag"] = fields.remove("selectedTag").unwrap_or(Value::Null);
        }
        response["nextCursor"] = Value::Null;
    }
    let mut refs = Vec::with_capacity(rows.len() + usize::from(page.selected_tag.is_some()));
    for (remote, name, oid) in rows {
        let mut row = json!({"name":name,"remote":remote,"favorite":!remote && favorites.contains(name)});
        row["commitId"] = Value::String(oid);
        refs.push(row);
    }
    if let Some(tag) = &page.selected_tag {
        refs.push(json!({"name":format!("tag: {}",tag.name),"commitId":tag.commit_oid,"remote":false,"favorite":false}));
    }
    response["refs"] = Value::Array(refs);
    Ok(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // Actual former implementation, including its field insertion order.
    fn legacy(
        response: &mut Value, root: &Path, scope: MobileGitBranchScope, head: Option<Oid>,
        selected: &[&MobileGitBranchRef], favorites: &HashSet<&str>, page: &MobileGitHistoryPage,
    ) -> (Sha256, Option<Vec<u8>>) {
        let mut refs = selected.iter().map(|reference| json!({
            "name": reference.name, "commitId": reference.oid.to_string(),
            "remote": reference.remote, "favorite":!reference.remote && favorites.contains(reference.name.as_str()),
        })).collect::<Vec<_>>();
        if let Some(tag) = &page.selected_tag {
            refs.push(json!({"name":format!("tag: {}",tag.name),"commitId":tag.commit_oid,"remote":false,"favorite":false}));
        }
        response["refs"] = json!(refs);
        let mut fingerprint = Sha256::new();
        if !page.enabled { return (fingerprint,None); }
        let identity = json!({"root":root.to_string_lossy(), "scope":scope.as_str(), "head":head.map(|oid|oid.to_string()),
            "selectedBranch":page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
            "selectedTag":page.selected_tag,
            "refs":selected.iter().map(|reference|json!([reference.remote,reference.name,reference.oid.to_string()])).collect::<Vec<_>>()});
        let bytes = serde_json::to_vec(&identity).unwrap();
        fingerprint.update(&bytes);
        response["paged"]=json!(true);
        response["selectedBranch"]=identity["selectedBranch"].clone();
        if page.selected_tag.is_some() { response["selectedTag"]=identity["selectedTag"].clone(); }
        response["nextCursor"]=Value::Null;
        (fingerprint, Some(bytes))
    }

    fn base() -> Value { json!({"branch":"main","branchScope":"all","commits":[],"truncated":false}) }

    #[test]
    fn mobile_git_history_identity_matches_legacy_bytes_and_responses() {
        let root = Path::new("E:/workspace/測試/quoted \"folder\"");
        let oid = Oid::from_str(&"a".repeat(40)).unwrap();
        let refs = [
            MobileGitBranchRef { name:"main".into(), oid, remote:false },
            MobileGitBranchRef { name:"feature/中文\\escaped\"".into(), oid, remote:false },
            MobileGitBranchRef { name:"origin/topic".into(), oid, remote:true },
        ];
        let all = refs.iter().collect::<Vec<_>>();
        let remote = vec![&refs[2]];
        let local = vec![&refs[0], &refs[1]];
        let empty = Vec::new();
        let favorites = HashSet::from(["main","origin/topic"]);
        let tag = json!({"name":"release/中文","objectOid":"b".repeat(40),"commitOid":"a".repeat(40)});
        for (scope, payload, selected, head, optional) in [
            (MobileGitBranchScope::All,json!({"paged":true}), &all, Some(oid), true),
            (MobileGitBranchScope::All,json!({"paged":true,"selectedBranch":{"name":"origin/topic","remote":true}}), &remote, None,false),
            (MobileGitBranchScope::All,json!({"paged":true,"selectedTag":tag}), &empty,None,false),
            (MobileGitBranchScope::Head,json!({"paged":true}), &empty,Some(oid),false),
            (MobileGitBranchScope::Remote,json!({"paged":true}), &remote,None,false),
            (MobileGitBranchScope::Local,json!({"paged":true}), &local,None,true),
            (MobileGitBranchScope::Favorites,json!({"paged":true}), &local,None,false),
            (MobileGitBranchScope::All,json!({}), &all,Some(oid),false),
        ] {
            let page = MobileGitHistoryPage::from_payload(&payload,scope).unwrap();
            assert_eq!(needs_optional_favorites(scope,&page), optional);
            let mut before=base();
            let (old, bytes)=legacy(&mut before,root,scope,head,selected,&favorites,&page);
            let mut after=base();
            let new=populate(&mut after,root,scope,head,selected,&favorites,&page).unwrap();
            assert_eq!(before,after);
            assert_eq!(old.finalize(),new.finalize());
            if let Some(bytes)=bytes {
                assert_eq!(bytes,serde_json::to_vec(&RootsIdentity {fields:&fields(root,scope,head,&page), refs:&rows(selected)}).unwrap());
            }
        }
    }

    #[test]
    fn mobile_git_history_identity_benchmarks_wide_catalog() {
        let refs = (0..512).map(|i| MobileGitBranchRef {
            name:format!("feature/branch-{i:04}/長名稱"),
            oid:Oid::from_str(&format!("{i:040x}")).unwrap(),
            remote:i>=256,
        }).collect::<Vec<_>>();
        let selected = refs.iter().collect::<Vec<_>>();
        let root = Path::new("E:/workspace/repository");
        let scope = MobileGitBranchScope::All;
        let page = MobileGitHistoryPage::from_payload(&json!({"paged":true}),scope).unwrap();
        let head = Some(refs[0].oid);
        let favorites = HashSet::from(["feature/branch-0000/長名稱"]);
        let mut old_time = std::time::Duration::ZERO;
        let mut new_time = std::time::Duration::ZERO;
        for round in 0..30 {
            let mut old=base();
            let mut new=base();
            let mut old_digest=None;
            let mut new_digest=None;
            for optimized in [round%2==0,round%2!=0] {
                let start=std::time::Instant::now();
                if optimized {
                    new_digest=Some(populate(&mut new,root,scope,head,&selected,&favorites,&page).unwrap().finalize());
                    new_time+=start.elapsed();
                } else {
                    old_digest=Some(legacy(&mut old,root,scope,head,&selected,&favorites,&page).0.finalize());
                    old_time+=start.elapsed();
                }
            }
            assert_eq!(old,new);
            assert_eq!(old_digest,new_digest);
        }
        eprintln!("Git history identity + ref response (512 refs, 30 paired rounds): legacy {:?}, narrow {:?}",old_time/30,new_time/30);
    }
}
