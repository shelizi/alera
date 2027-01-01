//! The consent page never gives more than the application asked for.
use super::*;

#[tokio::test]
async fn a_read_only_request_cannot_be_approved_for_writing() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let _lock = LOGIN_FIXTURE_LOCK.lock().await;
    let (cookie, ticket, csrf) = f.start_request_with(&[("scope", Some("alera.read"))]).await;
    let login = [
        ("request", ticket.as_str()),
        ("csrf", csrf.as_str()),
        ("action", "login"),
        ("login", LOGIN),
        ("password", PASSWORD),
    ];
    let page = f.form(&cookie, Some(&f.base), &login).await;
    assert_eq!(page.status(), 200);
    let page = page.text().await.unwrap();
    assert!(page.contains("value=\"read\""));
    assert!(!page.contains("value=\"write\""));
    let csrf = fixture::hidden(&page, "csrf");
    let approve = |access: &'static str| {
        [
            ("request", ticket.clone()),
            ("csrf", csrf.clone()),
            ("action", "approve".to_owned()),
            ("runtime", "pc".to_owned()),
            ("access", access.to_owned()),
        ]
    };
    for (access, status) in [("write", 400), ("read", 303)] {
        let form = approve(access);
        let form: Vec<_> = form
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let response = f.form(&cookie, Some(&f.base), &form).await;
        assert_eq!(response.status(), status, "{access}");
    }
}

#[tokio::test]
async fn a_write_request_still_starts_with_read_only_selected() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let _lock = LOGIN_FIXTURE_LOCK.lock().await;
    let (cookie, ticket, csrf) = f
        .start_request_with(&[("scope", Some("alera.read alera.write"))])
        .await;
    let login = [
        ("request", ticket.as_str()),
        ("csrf", csrf.as_str()),
        ("action", "login"),
        ("login", LOGIN),
        ("password", PASSWORD),
    ];
    let page = f.form(&cookie, Some(&f.base), &login).await;
    assert_eq!(page.status(), 200);
    let page = page.text().await.unwrap();
    assert!(page.contains("value=\"read\" checked"));
    assert!(page.contains("value=\"write\">"));
}
