use jmcp_api::{PUBLIC_HTTP_ROUTES, PUBLIC_STREAM_CHANNELS};

const OPENAPI: &str = include_str!("../../../contracts/openapi/jmcp-api.openapi.yaml");
const ASYNCAPI: &str = include_str!("../../../contracts/asyncapi/jmcp-streams.asyncapi.yaml");

#[test]
fn openapi_declares_public_routes() {
    assert!(OPENAPI.contains("Contract zone: verified by just contract-drift"));
    for route in PUBLIC_HTTP_ROUTES {
        let needle = format!("  {route}:");
        assert!(
            OPENAPI.contains(&needle),
            "OpenAPI contract missing {route}"
        );
    }
}

#[test]
fn asyncapi_declares_stream_channels() {
    assert!(ASYNCAPI.contains("Contract zone: verified by just contract-drift"));
    for channel in PUBLIC_STREAM_CHANNELS {
        assert!(
            ASYNCAPI.contains(channel),
            "AsyncAPI contract missing {channel}"
        );
    }
}
