//! OpenAPI route-coverage contract test.
//!
//! Asserts that every axum route registered in the JMCP API router
//! (`crates/jmcp-api/src/routes.rs`) is documented in the authored
//! `contracts/openapi/jmcp-api.openapi.yaml`, and that the OpenAPI document
//! declares no operation that the
//! router does not serve. This keeps the authored contract and the live router in
//! lockstep: adding or removing a route without updating the contract fails CI.
//!
//! The check is deterministic and offline. It parses source text only — the
//! router source and the YAML document — performing no network or service calls,
//! and sorts every diff for stable output. It relies on the documented
//! indentation conventions of the authored OpenAPI document (path keys at
//! two-space indent, HTTP method keys at four-space indent) rather than a YAML
//! dependency, so the workspace gains no new crates.
//!
//! Streaming surfaces (`/events`, `/plans/:id/stream`, the JITUX SSE/ws routes)
//! are HTTP GET routes and are covered here; their message/frame shapes are
//! additionally documented in `contracts/asyncapi/jmcp-streams.asyncapi.yaml`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const HTTP_METHODS: [&str; 7] = ["get", "post", "put", "delete", "patch", "head", "options"];

fn repo_root() -> PathBuf {
    // crates/jmcp-api -> repo root is two parents up from CARGO_MANIFEST_DIR.
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("crates/jmcp-api has a grandparent directory")
        .to_path_buf()
}

/// Convert an axum `:param` path segment into the OpenAPI `{param}` form.
fn axum_to_openapi_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j] == b'_' || bytes[j].is_ascii_alphanumeric()) {
                j += 1;
            }
            out.push('{');
            out.push_str(&path[i + 1..j]);
            out.push('}');
            i = j;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn first_string_literal(arg: &str) -> Option<&str> {
    let start = arg.find('"')? + 1;
    let end = arg[start..].find('"')? + start;
    Some(&arg[start..end])
}

/// Extract `(METHOD, openapi_path)` pairs registered by `router()`.
fn extract_router_routes(source: &str) -> BTreeSet<(String, String)> {
    let start = source
        .find("Router::new()")
        .expect("routes.rs must contain Router::new()");
    let end = source[start..]
        .find(".with_state")
        .map(|offset| start + offset)
        .expect("routes.rs router() must terminate with .with_state");
    let body = &source[start..end];

    let mut routes = BTreeSet::new();
    let marker = ".route(";
    let mut index = 0;
    while let Some(found) = body[index..].find(marker) {
        let call = index + found;
        let mut cursor = call + marker.len();
        let mut depth = 1usize;
        let arg_start = cursor;
        while depth > 0 {
            let ch = body[cursor..]
                .chars()
                .next()
                .expect("balanced parentheses in a .route(...) call");
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            cursor += ch.len_utf8();
        }
        let arg = &body[arg_start..cursor - 1];
        index = cursor;

        let raw_path = first_string_literal(arg)
            .unwrap_or_else(|| panic!("a .route(...) call had no path literal: {arg}"));
        let path = axum_to_openapi_path(raw_path);

        let mut methods = BTreeSet::new();
        for method in HTTP_METHODS {
            // Match a method-router constructor like `get(` / `.post(`.
            let needle = format!("{method}(");
            let mut search = 0;
            while let Some(pos) = arg[search..].find(&needle) {
                let abs = search + pos;
                let preceded_by_ident = abs
                    .checked_sub(1)
                    .map(|p| {
                        let prev = arg.as_bytes()[p];
                        prev == b'_' || prev.is_ascii_alphanumeric()
                    })
                    .unwrap_or(false);
                if !preceded_by_ident {
                    methods.insert(method.to_uppercase());
                }
                search = abs + needle.len();
            }
        }
        assert!(
            !methods.is_empty(),
            "a .route(...) call declared no HTTP method for path {path}"
        );
        for method in methods {
            routes.insert((method, path.clone()));
        }
    }
    routes
}

/// Extract `(METHOD, path)` pairs documented under the `paths:` section.
///
/// Scans the region between the top-level `paths:` key and the next top-level
/// key, treating two-space-indented keys that start with `/` as paths and
/// four-space-indented HTTP-method keys beneath them as operations.
fn extract_documented_routes(yaml: &str) -> BTreeSet<(String, String)> {
    let mut documented = BTreeSet::new();
    let mut in_paths = false;
    let mut current_path: Option<String> = None;

    for line in yaml.lines() {
        if line.is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        // A non-indented, non-list key marks a top-level section boundary.
        let is_top_level = !line.starts_with(' ') && !line.starts_with('-');
        if is_top_level {
            in_paths = line.starts_with("paths:");
            current_path = None;
            continue;
        }
        if !in_paths {
            continue;
        }
        // Path entry: exactly two-space indent, key begins with '/'.
        if line.starts_with("  /") && !line.starts_with("   ") {
            let key = line.trim();
            if let Some(stripped) = key.strip_suffix(':') {
                current_path = Some(stripped.to_string());
            } else {
                current_path = key.split(':').next().map(str::to_string);
            }
            continue;
        }
        // Operation entry: exactly four-space indent, key is an HTTP method.
        if line.starts_with("    ") && !line.starts_with("     ") {
            let key = line.trim_end();
            let key = key.trim_start();
            if let Some(name) = key.strip_suffix(':') {
                if HTTP_METHODS.contains(&name) {
                    if let Some(path) = &current_path {
                        documented.insert((name.to_uppercase(), path.clone()));
                    }
                }
            }
        }
    }
    documented
}

#[test]
fn every_router_route_is_documented_in_openapi() {
    let root = repo_root();
    let router_src = root.join("crates/jmcp-api/src/routes.rs");
    let openapi = root.join("contracts/openapi/jmcp-api.openapi.yaml");

    let source = std::fs::read_to_string(&router_src)
        .unwrap_or_else(|err| panic!("read {}: {err}", router_src.display()));
    let yaml = std::fs::read_to_string(&openapi)
        .unwrap_or_else(|err| panic!("read {}: {err}", openapi.display()));

    let router_routes = extract_router_routes(&source);
    let documented_routes = extract_documented_routes(&yaml);

    assert!(
        !router_routes.is_empty(),
        "no routes were parsed from {}; the parser must be updated",
        router_src.display()
    );
    assert!(
        !documented_routes.is_empty(),
        "no operations were parsed from {}; the parser must be updated",
        openapi.display()
    );

    let undocumented: Vec<_> = router_routes.difference(&documented_routes).collect();
    let extraneous: Vec<_> = documented_routes.difference(&router_routes).collect();

    let covered = router_routes.intersection(&documented_routes).count();
    println!(
        "openapi-route-coverage: documented {covered}/{} router routes ({} operations in {})",
        router_routes.len(),
        documented_routes.len(),
        openapi.display()
    );

    assert!(
        undocumented.is_empty(),
        "routes served by the router but NOT documented in {}: {undocumented:?}",
        openapi.display()
    );
    assert!(
        extraneous.is_empty(),
        "operations documented in {} but NOT served by the router: {extraneous:?}",
        openapi.display()
    );
}

#[test]
fn asyncapi_documents_the_streaming_routes() {
    // The SSE/WebSocket surfaces are GET routes covered by the OpenAPI test
    // above; this asserts their message contract is also present in the
    // AsyncAPI document so streaming changes cannot land without updating the
    // streaming contract.
    let root = repo_root();
    let asyncapi = root.join("contracts/asyncapi/jmcp-streams.asyncapi.yaml");
    let yaml = std::fs::read_to_string(&asyncapi)
        .unwrap_or_else(|err| panic!("read {}: {err}", asyncapi.display()));

    for address in [
        "/events",
        "/plans/{id}/stream",
        "/agent-sessions/{id}/stream",
        "/agent-sessions/{id}/ws",
        "/jitux/sessions/{sessionId}/stream",
        "/jitux/sessions/{sessionId}/ws",
    ] {
        assert!(
            yaml.contains(&format!("address: {address}")),
            "{} is missing a channel address for {address}",
            asyncapi.display()
        );
    }
}
