use crate::microtasks::MICROTASK_COUNT;
use crate::runtime_health::{
    local_gpu_inventory_health, local_model_inventory_health, local_speech_inventory_health,
};
use jmcp_domain::{InventoryCard, InventoryCardKind};
use uuid::Uuid;

pub(crate) fn with_runtime_inventory(mut cards: Vec<InventoryCard>) -> Vec<InventoryCard> {
    for card in runtime_inventory_cards() {
        if !cards.iter().any(|existing| existing.name == card.name) {
            cards.push(card);
        }
    }
    cards
}

pub(crate) fn runtime_inventory_cards() -> Vec<InventoryCard> {
    let gpu = local_gpu_inventory_health();
    let models = local_model_inventory_health();
    let speech = local_speech_inventory_health();
    vec![
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555554"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.microtask-planner".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec!["plan microtasks".to_owned(), "route work-orders".to_owned()],
            disallowed_uses: vec![
                "direct persistent mutation".to_owned(),
                "unreviewed execution".to_owned(),
            ],
            cost: "local scheduler budget".to_owned(),
            tests: vec!["cargo test -p jmcp-app".to_owned()],
            safety_case: "Microtask planner stays inside JMCP-owned execution and replay lanes."
                .to_owned(),
            health: models.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: Some(MICROTASK_COUNT as u32),
        },
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555555"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.attention.policy".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec![
                "rank attention packets".to_owned(),
                "surface decisions".to_owned(),
            ],
            disallowed_uses: vec!["expose raw secrets".to_owned()],
            cost: "local reasoning budget".to_owned(),
            tests: vec!["cargo test -p jmcp-attention".to_owned()],
            safety_case: "Attention policy only sorts and gates locally persisted packets."
                .to_owned(),
            health: gpu.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: None,
        },
        InventoryCard {
            id: uuid("55555555-5555-4555-8555-555555555556"),
            kind: InventoryCardKind::Tool,
            name: "jmcp.voice.assistant".to_owned(),
            owner: "jmcp".to_owned(),
            allowed_uses: vec!["voice intake".to_owned(), "text intake".to_owned()],
            disallowed_uses: vec!["direct browser exfiltration".to_owned()],
            cost: "voice transcription budget".to_owned(),
            tests: vec!["npm test --workspace @jmcp/cockpit".to_owned()],
            safety_case: "Voice assistant remains local and only records approved responses."
                .to_owned(),
            health: speech.health,
            repo: Some("JMCP".to_owned()),
            provider: Some("jmcp".to_owned()),
            queue: None,
        },
    ]
}

fn uuid(value: &str) -> Uuid {
    match Uuid::parse_str(value) {
        Ok(uuid) => uuid,
        Err(_) => Uuid::new_v4(),
    }
}
