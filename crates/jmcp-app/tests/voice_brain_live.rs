//! Live voice-brain round-trip (env-gated; excluded from CI).
//!
//! Proves the JARVIS core end-to-end against the real jnoccio reasoner: a
//! persistent session where turn 2 recalls a fact only available from turn 1's
//! memory (JMCP owns the session; jekko reasons statelessly per turn). Run with:
//!
//! ```text
//! JNOCCIO_BASE_URL=http://127.0.0.1:4317 \
//! JNOCCIO_API_KEY=$(grep '^JNOCCIO_DEVELOPER_KEY=' ~/.jekko/users/user_1/llm.env | cut -d= -f2-) \
//! JMCP_JNOCCIO_LIVE=1 \
//! cargo test -p jmcp-app --test voice_brain_live -- --ignored --nocapture
//! ```

use jmcp_app::AppState;
use jmcp_store::SqliteStore;

#[test]
#[ignore = "requires a live jnoccio reasoner; gated by JMCP_JNOCCIO_LIVE=1"]
fn live_two_turn_session_recalls_memory() {
    if std::env::var("JMCP_JNOCCIO_LIVE").ok().as_deref() != Some("1") {
        eprintln!(
            "skipping: set JMCP_JNOCCIO_LIVE=1 (and JNOCCIO_BASE_URL/JNOCCIO_API_KEY) to run"
        );
        return;
    }

    let app = AppState::new(SqliteStore::in_memory().unwrap());
    let session = app.create_brain_session().expect("create session");

    let turn1 = app
        .run_brain_turn_live(
            session.id,
            "Please remember this for later: my project code word is orchid.",
        )
        .expect("turn 1 live round-trip");
    eprintln!("turn 1 answer: {}", turn1.answer);

    let turn2 = app
        .run_brain_turn_live(session.id, "What is my project code word?")
        .expect("turn 2 live round-trip");
    eprintln!("turn 2 answer: {}", turn2.answer);

    // The only way turn 2 can know "orchid" is from turn-1 session memory.
    assert!(
        turn2.answer.to_lowercase().contains("orchid"),
        "turn 2 must recall the code word from session memory; got: {}",
        turn2.answer
    );

    // The full conversation persisted (two turns).
    let reloaded = app.get_brain_session(session.id).unwrap().unwrap();
    assert_eq!(reloaded.turns.len(), 2, "both turns must be persisted");
    eprintln!("LIVE PROOF OK: 2-turn session, memory recalled across turns");
}
