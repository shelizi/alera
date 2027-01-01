//! The reverse proxy passes only the paths it lists, so a route missing there
//! answers 404 in production and nowhere else. This compares the two.
use std::{collections::BTreeSet, fs, path::Path};

/// Not part of the public private server: the hosted API and the Web Admin.
const OTHER_LISTENERS: [&str; 2] = ["api.rs", "private_web_admin"];

fn literal(text: &str) -> Option<&str> {
    let text = text.trim_start().strip_prefix('"')?;
    text.split_once('"').map(|(value, _)| value)
}

fn collect(directory: &Path, routes: &mut BTreeSet<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            collect(&path, routes);
            continue;
        }
        if !name.ends_with(".rs")
            || name.contains("tests")
            || name.ends_with("scenarios.rs")
            || OTHER_LISTENERS.iter().any(|other| name.starts_with(other))
        {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        // Test modules with a body end a file and serve fixtures of their own.
        // A `mod tests;` line may stand above the routes.
        let end = source
            .match_indices("#[cfg(test)]\nmod ")
            .find(|(at, found)| {
                let line = source[at + found.len()..].lines().next();
                line.is_some_and(|line| line.ends_with('{'))
            })
            .map_or(source.len(), |(at, _)| at);
        let source = &source[..end];
        for call in source.split(".route(").skip(1) {
            // A `route()` accessor, not a route of the server.
            if call.starts_with(')') {
                continue;
            }
            if let Some(route) = literal(call) {
                routes.insert(route.to_owned());
            } else {
                // Only the configuration documents build their paths.
                assert!(
                    call.trim_start().starts_with("prefix")
                        || call.trim_start().starts_with("&format!(\"{prefix}"),
                    "{name}: write the route path as a literal"
                );
            }
        }
        for call in source.split("configuration_routes(").skip(1) {
            if let Some(prefix) = literal(call) {
                routes.insert(prefix.to_owned());
                routes.insert(format!("{prefix}/history"));
                routes.insert(format!("{prefix}/revisions/{{revision}}"));
            }
        }
    }
}

/// The paths of one named matcher of the proxy configuration.
fn matcher<'a>(caddy: &'a str, name: &str) -> Vec<&'a str> {
    let inline = format!("@{name} path ");
    if let Some(line) = caddy.lines().find_map(|l| l.trim().strip_prefix(&inline)) {
        return line.split_whitespace().collect();
    }
    let block = caddy
        .split_once(&format!("@{name} {{"))
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(block, _)| block)
        .unwrap_or_else(|| panic!("no matcher @{name}"));
    block
        .lines()
        .find_map(|l| l.trim().strip_prefix("path "))
        .unwrap()
        .split_whitespace()
        .collect()
}

/// A route with its parameters filled in, against one Caddy path pattern.
fn passes(pattern: &str, route: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => route.starts_with(prefix),
        None => pattern == route,
    }
}

#[test]
fn the_proxy_lists_exactly_the_public_routes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut routes = BTreeSet::new();
    collect(&root.join("src"), &mut routes);
    for known in ["/health", "/mcp", "/oauth/token", "/v1/configuration/bots"] {
        assert!(routes.contains(known), "the route scan missed {known}");
    }
    let caddy = fs::read_to_string(root.join("deploy/private/alera-api.caddy"))
        .unwrap()
        .replace("\r\n", "\n");
    let listed: Vec<&str> = ["mcp", "api"]
        .iter()
        .flat_map(|name| matcher(&caddy, name))
        .collect();

    let missing: Vec<_> = routes
        .iter()
        .filter(|route| !listed.iter().any(|pattern| passes(pattern, route)))
        .collect();
    assert!(
        missing.is_empty(),
        "routes the proxy does not pass: {missing:?}"
    );
    let unused: Vec<_> = listed
        .iter()
        .filter(|pattern| !routes.iter().any(|route| passes(pattern, route)))
        .collect();
    assert!(unused.is_empty(), "proxy paths without a route: {unused:?}");

    // Documents are larger than the limit of every other request.
    let uploads = matcher(&caddy, "configuration_upload");
    for document in routes
        .iter()
        .filter_map(|route| route.strip_suffix("/history"))
    {
        assert!(uploads.contains(&document), "{document} cannot be uploaded");
    }
}
