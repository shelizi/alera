use super::super::bot_worker_dispatch_tests::Fixture;
use super::*;
use git2::Signature;

const SCOPE: &str = r#"["project",null]"#;

/// A project with `main`, `topic` and `origin/shared`.
async fn in_repository() -> Fixture {
    let fixture = Fixture::new(true).await;
    let repo = Repository::init(fixture.dir.path().join("project")).unwrap();
    let who = Signature::now("A", "a@example.com").unwrap();
    let tree = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree).unwrap();
    let id = repo
        .commit(Some("refs/heads/main"), &who, &who, "one", &tree, &[])
        .unwrap();
    for name in [
        "refs/heads/topic",
        "refs/remotes/origin/shared",
        "refs/remotes/origin/HEAD",
    ] {
        repo.reference(name, id, false, "test").unwrap();
    }
    fixture
}

async fn ask(fixture: &Fixture, args: Value) -> HostResult<Value> {
    let store = fixture.actor.runtime_store.clone();
    let agent = &fixture.actor.management_agent;
    let lease = agent.search_lease(&fixture.generation, &fixture.token);
    let asked = BranchFavorites::parse(args.as_object().unwrap()).unwrap();
    branch_favorites(store, lease.unwrap(), asked).await
}

async fn stored(fixture: &Fixture) -> Value {
    let all = fixture.actor.runtime_store.git_favorites_snapshot().await;
    all.unwrap()["scopes"][SCOPE].clone()
}

async fn star(fixture: &Fixture, names: &[&str]) {
    let names: Vec<_> = names.iter().map(|name| name.to_string()).collect();
    let store = &fixture.actor.runtime_store;
    store
        .git_favorites_compare_and_set(SCOPE, &[], &names)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_branch_is_added_once_beside_those_of_the_user_and_taken_back() {
    let fixture = in_repository().await;
    star(&fixture, &["main"]).await;
    let add = json!({"action":"add","projectId":"project","branches":["topic","refs/heads/main"]});
    let done = ask(&fixture, add.clone()).await.unwrap();
    assert_eq!(done["favorites"], json!(["main", "topic"]));
    assert_eq!(done["added"], json!(["topic"]));
    assert_eq!(done["alreadyFavorites"], json!(["main"]));
    assert_eq!(done["changed"], true);
    assert_eq!(stored(&fixture).await, json!(["main", "topic"]));

    let again = ask(&fixture, add).await.unwrap();
    assert_eq!(again["changed"], false);
    assert_eq!(again["alreadyFavorites"], json!(["topic", "main"]));

    let remove = json!({"action":"remove","workspaceId":"workspace","branches":["topic","other"]});
    let removed = ask(&fixture, remove).await.unwrap();
    assert_eq!(removed["removed"], json!(["topic"]));
    assert_eq!(removed["notFavorites"], json!(["other"]));
    assert_eq!(stored(&fixture).await, json!(["main"]));
}

#[tokio::test]
async fn an_unknown_branch_changes_nothing_and_names_similar_ones() {
    let fixture = in_repository().await;
    for (name, similar) in [("shared", "origin/shared"), ("MAIN", "main")] {
        let add = json!({"action":"add","projectId":"project","branches":["topic",name]});
        let error = ask(&fixture, add).await.unwrap_err().to_string();
        assert!(error.contains(similar), "{error}");
    }
    let add = json!({"action":"add","projectId":"project","branches":["origin/HEAD"]});
    assert!(ask(&fixture, add).await.is_err());
    assert_eq!(stored(&fixture).await, Value::Null);
}

const FULL: &str = "refs/remotes/origin/shared";

#[tokio::test]
async fn both_names_of_a_remote_branch_are_one_favorite() {
    let fixture = in_repository().await;
    star(&fixture, &[FULL]).await;
    let add = json!({"action":"add","projectId":"project","branches":["origin/shared",FULL]});
    let seen = ask(&fixture, add.clone()).await.unwrap();
    assert_eq!(seen["alreadyFavorites"], json!(["origin/shared"]));
    assert_eq!(seen["changed"], false);
    assert_eq!(stored(&fixture).await, json!([FULL]), "it is not rewritten");
    let remove = json!({"action":"remove","projectId":"project","branches":["origin/shared"]});
    let removed = ask(&fixture, remove).await.unwrap();
    assert_eq!(removed["removed"], json!(["origin/shared"]));
    assert_eq!(removed["favorites"], json!([]));
    let added = ask(&fixture, add).await.unwrap();
    assert_eq!(added["favorites"], json!(["origin/shared"]));
}

#[tokio::test]
async fn a_local_branch_with_the_name_of_a_remote_one_is_kept_apart() {
    let fixture = in_repository().await;
    let repo = Repository::open(fixture.dir.path().join("project")).unwrap();
    let main = repo.refname_to_id("refs/heads/main").unwrap();
    let main = repo.find_commit(main).unwrap();
    repo.branch("origin/shared", &main, false).unwrap();
    star(&fixture, &["origin/shared"]).await;
    let one =
        |action: &str, name: &str| json!({"action":action,"projectId":"project","branches":[name]});
    let added = ask(&fixture, one("add", FULL)).await.unwrap();
    assert_eq!(added["favorites"], json!(["origin/shared", FULL]));
    let removed = ask(&fixture, one("remove", "origin/shared")).await.unwrap();
    assert_eq!(removed["favorites"], json!([FULL]));
}

#[tokio::test]
async fn favorites_without_a_branch_are_named_and_can_be_removed() {
    let fixture = in_repository().await;
    star(&fixture, &["main", "gone"]).await;
    let list = json!({"action":"list","projectId":"project"});
    let listed = ask(&fixture, list).await.unwrap();
    assert_eq!(listed["favorites"], json!(["main", "gone"]));
    assert_eq!(listed["missing"], json!(["gone"]));
    assert_eq!(listed["changed"], false);
    let remove = json!({"action":"remove","projectId":"project","branches":["gone"]});
    let removed = ask(&fixture, remove).await.unwrap();
    assert_eq!(removed["favorites"], json!(["main"]));
    assert!(removed.get("missing").is_none());
}

#[tokio::test]
async fn a_full_list_and_unknown_places_are_refused() {
    let fixture = in_repository().await;
    let many: Vec<_> = (0..MAX_FAVORITES).map(|n| format!("b{n}")).collect();
    let many: Vec<_> = many.iter().map(String::as_str).collect();
    star(&fixture, &many).await;
    let add = json!({"action":"add","projectId":"project","branches":["main"]});
    let error = ask(&fixture, add).await.unwrap_err().to_string();
    assert!(error.contains("80"), "{error}");
    assert_eq!(stored(&fixture).await, json!(many));
    for place in ["projectId", "workspaceId"] {
        let mut list = json!({"action":"list"});
        list[place] = json!("nowhere");
        assert!(ask(&fixture, list).await.is_err());
    }
}
