//! Connectors to outside services.
use super::super::request_route_policy::LOCAL;
use super::{request, Request};

pub(super) const REQUESTS: &[Request] = &[
    request("connector.list", LOCAL),
    request("connector.set", LOCAL),
    request("connector.setSecret", LOCAL),
    request("connector.test", LOCAL),
];
