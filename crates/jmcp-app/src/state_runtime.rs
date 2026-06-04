use jmcp_domain::{AdapterHealth, HealthLevel, JailgunRegistration, ServiceCard, SystemStatus};

use crate::runtime_health::{
    command_available, jailgun_health, jeryu_health, local_gpu_inventory_health,
    local_model_inventory_health, local_speech_inventory_health, microtask_planner_health,
};
use crate::{AppResult, AppState};

impl AppState {
    pub fn list_adapter_health(&self) -> AppResult<Vec<AdapterHealth>> {
        let mut health = self
            .store
            .lock()
            .expect("store lock")
            .list_adapter_health()?;
        for detected in [
            jeryu_health(),
            self.jailgun_adapter_health(),
            microtask_planner_health(),
            local_gpu_inventory_health(),
            local_model_inventory_health(),
            local_speech_inventory_health(),
        ] {
            if !health.iter().any(|item| item.name == detected.name) {
                health.push(detected);
            }
        }
        Ok(health)
    }

    pub fn jailgun_registration(&self) -> AppResult<Option<JailgunRegistration>> {
        Ok(self
            .store
            .lock()
            .expect("store lock")
            .jailgun_registration()?)
    }

    pub fn record_jailgun_registration(&self, registration: &JailgunRegistration) -> AppResult<()> {
        self.store
            .lock()
            .expect("store lock")
            .record_jailgun_registration(registration)?;
        Ok(())
    }

    pub fn jailgun_adapter_health(&self) -> AdapterHealth {
        match self.jailgun_registration() {
            Ok(Some(registration)) => AdapterHealth {
                name: "jailgun".to_owned(),
                health: if !registration.token_present {
                    HealthLevel::Blocked
                } else if registration.mcp_reachable {
                    HealthLevel::Nominal
                } else {
                    HealthLevel::Degraded
                },
                endpoint: Some(registration.endpoint.clone()),
                detail: registration
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "Jailgun registration is persisted".to_owned()),
                checked_at: registration.last_checked_at,
            },
            _ => jailgun_health(),
        }
    }

    pub fn service_cards(&self) -> Vec<ServiceCard> {
        vec![
            ServiceCard {
                name: "jmcpd".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jmcp/*".to_owned()],
                capabilities: vec!["work-orders".to_owned(), "replay".to_owned()],
            },
            ServiceCard {
                name: "jmcp.microtask-planner".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/microtasks/*".to_owned(), "*/jmcp/*".to_owned()],
                capabilities: vec![
                    "microtask-catalog".to_owned(),
                    "queue-signed-work-orders".to_owned(),
                ],
            },
            ServiceCard {
                name: "jankurai".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jankurai/*".to_owned()],
                capabilities: vec!["local-cli".to_owned()],
            },
            ServiceCard {
                name: "jeryu".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jeryu/*".to_owned()],
                capabilities: vec!["health".to_owned(), "status".to_owned()],
            },
            ServiceCard {
                name: "jailgun".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jailgun/*".to_owned()],
                capabilities: vec![
                    "bounded-chatgpt-capture".to_owned(),
                    "run-agent".to_owned(),
                    "review-packet".to_owned(),
                ],
            },
            ServiceCard {
                name: "jekko".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/*".to_owned()],
                capabilities: vec!["headless".to_owned()],
            },
            ServiceCard {
                name: "local-model-inventory".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/local-model-*".to_owned()],
                capabilities: vec![
                    "model-root-inventory".to_owned(),
                    "gpu-inventory".to_owned(),
                ],
            },
            ServiceCard {
                name: "local-speech-inventory".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                subjects: vec!["*/jekko/local-speech-*".to_owned()],
                capabilities: vec!["asr-inventory".to_owned(), "tts-inventory".to_owned()],
            },
        ]
    }

    pub fn systems(&self) -> Vec<SystemStatus> {
        let jeryu = jeryu_health();
        let jailgun = self.jailgun_adapter_health();
        let gpu = local_gpu_inventory_health();
        let model = local_model_inventory_health();
        let speech = local_speech_inventory_health();
        vec![
            SystemStatus {
                name: "jmcpd".to_owned(),
                role: "authority kernel".to_owned(),
                health: HealthLevel::Nominal,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "local".to_owned(),
            },
            SystemStatus {
                name: "jmcp.microtask-planner".to_owned(),
                role: "microtask catalog and queue planner".to_owned(),
                health: HealthLevel::Nominal,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "queue-only".to_owned(),
            },
            SystemStatus {
                name: "jeryu".to_owned(),
                role: "evidence runner".to_owned(),
                health: jeryu.health,
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: match jeryu.endpoint {
                    Some(endpoint) => endpoint,
                    None => "absent".to_owned(),
                },
            },
            SystemStatus {
                name: "jankurai".to_owned(),
                role: "standards memory".to_owned(),
                health: command_available("jankurai"),
                jcp: jcp_core::JCP_VERSION.to_owned(),
                latency: "local-cli".to_owned(),
            },
            SystemStatus {
                name: "jailgun".to_owned(),
                role: "bounded ChatGPT capture".to_owned(),
                health: jailgun.health,
                jcp: "adapter".to_owned(),
                latency: match jailgun.endpoint {
                    Some(endpoint) => endpoint,
                    None => "not configured".to_owned(),
                },
            },
            SystemStatus {
                name: "jekko".to_owned(),
                role: "headless worker".to_owned(),
                health: command_available("jekko"),
                jcp: "adapter".to_owned(),
                latency: "disabled unless configured".to_owned(),
            },
            SystemStatus {
                name: "local-gpu".to_owned(),
                role: "GPU inventory".to_owned(),
                health: gpu.health,
                jcp: "inventory".to_owned(),
                latency: gpu.detail,
            },
            SystemStatus {
                name: "local-models".to_owned(),
                role: "local model root inventory".to_owned(),
                health: model.health,
                jcp: "inventory".to_owned(),
                latency: model.detail,
            },
            SystemStatus {
                name: "local-speech".to_owned(),
                role: "ASR/TTS inventory".to_owned(),
                health: speech.health,
                jcp: "inventory".to_owned(),
                latency: speech.detail,
            },
        ]
    }
}
