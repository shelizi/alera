#![cfg(test)]
//! What every request was allowed to do before the policies became one table.
//!
//! The two files were written from the code of that time and hold the complete
//! answer for each request, also for those the Host knows and a phone may not
//! send. A line changes only when a permission or a route is meant to change.
use super::management_mobile_requests::{mobile_fields, permitted};
use super::mobile_gateway_surface::mobile_request_allowed;
use super::request_route_policy::{request_route_policy, RequestRoutePolicy};
use alera_core::runtime::ManagementMobileAccess;

const ROUTES: &str = include_str!("request_policy_snapshot/routes.txt");
const MANAGEMENT: &str = include_str!("request_policy_snapshot/management.txt");

/// Every field is named, so that a new one has to be added here as well.
fn route(name: &str) -> String {
    let RequestRoutePolicy {
        handler_family,
        mobile_allowed,
        runtime_mutation,
        post_response,
        deferred_read,
        deferred_write,
        coalesced_read,
        deferred_job,
        mobile_deferred,
        conditional_deferred,
    } = request_route_policy(name);
    let routes: Vec<String> = [
        deferred_read.map(|to| format!("read:{to:?}")),
        deferred_write.map(|to| format!("write:{to:?}")),
        coalesced_read.map(|to| format!("coalesced:{to:?}")),
        deferred_job.map(|to| format!("job:{to:?}")),
        mobile_deferred.map(|to| format!("phone:{to:?}")),
        conditional_deferred.map(|to| format!("conditional:{to:?}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let sender = if mobile_allowed { "phone" } else { "local" };
    let route = if routes.is_empty() {
        "-".to_owned()
    } else {
        routes.join(" ")
    };
    format!(
        "{name}\t{sender}\t{handler_family:?}\t{runtime_mutation:?}\t{post_response:?}\t{route}"
    )
}

fn management(method: &str) -> String {
    use ManagementMobileAccess::*;
    let modes: Vec<String> = [Disabled, ReadOnly, Control, Review]
        .into_iter()
        .filter(|mode| permitted(*mode, method))
        .map(|mode| format!("{mode:?}"))
        .collect();
    let or_none = |list: String| if list.is_empty() { "-".into() } else { list };
    let modes = or_none(modes.join(","));
    match mobile_fields(method) {
        Some((fields, session, generation)) => format!(
            "{method}\t{}\t{}\t{}\t{modes}",
            or_none(fields.join(",")),
            if session { "session" } else { "-" },
            if generation { "generation" } else { "-" },
        ),
        None => format!("{method}\trefused\t-\t-\t{modes}"),
    }
}

/// All differences at once, because one alone hides how far a change reaches.
fn assert_unchanged(before: &str, now: impl Fn(&str) -> String) {
    let changed: Vec<String> = before
        .lines()
        .filter_map(|line| {
            let now = now(line.split('\t').next().unwrap());
            (now != line).then(|| format!("- {line}\n+ {now}"))
        })
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn every_request_keeps_its_route_and_who_may_send_it() {
    assert_eq!(ROUTES.lines().count(), 731);
    assert_unchanged(ROUTES, route);
    for line in ROUTES.lines() {
        let mut columns = line.split('\t');
        let name = columns.next().unwrap();
        let allowed = columns.next() == Some("phone");
        assert_eq!(mobile_request_allowed(name), allowed, "{name}");
    }
}

#[test]
fn every_management_request_of_a_phone_keeps_its_fields_and_access() {
    assert_eq!(MANAGEMENT.lines().count(), 108);
    assert_unchanged(MANAGEMENT, management);
}
