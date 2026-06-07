mod routes;
mod routes_extra;
mod universe;
mod universe_helpers;

#[cfg(test)]
mod tests;

pub use routes::router;

pub const CONTRACT_HEADER: &str = "JMCP; JCP/1.0.0; JPCM; api=1";

pub const PUBLIC_HTTP_ROUTES: &[&str] = &[
    "/health",
    "/runtime",
    "/contract",
    "/systems",
    "/microtasks",
    "/microtasks/queue",
    "/microtasks/{id}/submit",
    "/autonomous-actions",
    "/autonomous-actions/{id}/submit",
    "/autonomous-actions/{id}/queue-microtasks",
    "/work-orders",
    "/work-orders/{id}",
    "/approvals",
    "/approval-challenges",
    "/approvals/approve",
    "/approvals/deny",
    "/approvals/decisions",
    "/leases",
    "/evidence",
    "/voice-turns",
    "/voice/turns",
    "/voice/brain/manifest",
    "/voice/brain/approvals",
    "/voice/brain/tool-policy",
    "/voice/brain/ledgers",
    "/voice/brain/turns/{id}",
    "/voice-sessions",
    "/voice-text",
    "/attention-packets",
    "/attention-inbox",
    "/attention",
    "/memory-records",
    "/memory-proposals",
    "/memory",
    "/inventory-cards",
    "/inventory",
    "/promotion-decisions",
    "/universe",
    "/incidents",
    "/adapters",
    "/ecosystem",
    "/effects",
    "/replay",
    "/events",
    "/jitux/sessions/{id}/stream",
];

pub const PUBLIC_STREAM_CHANNELS: &[&str] = &["/events", "/jitux/sessions/{id}/stream"];
