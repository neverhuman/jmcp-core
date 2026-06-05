use jmcp_domain::{CapabilityCard, HealthLevel};
use std::path::Path;

use crate::runtime_health::{command_available, jailgun_health, jeryu_health};

pub(in crate::toolplane) fn builtin_capabilities() -> Vec<CapabilityCard> {
    let jeryu = jeryu_health();
    let jailgun = jailgun_health();
    let jankurai = command_available("jankurai");
    let jekko = command_available("jekko");
    let veox = if Path::new("/home/ubuntu/veox-split").exists() {
        HealthLevel::Watch
    } else {
        HealthLevel::Degraded
    };

    let mut cards = Vec::new();
    cards.extend(super::capabilities_jmcp::cards(jeryu.health, jekko));
    cards.extend(super::capabilities_jeryu::cards(jeryu.health));
    cards.extend(super::capabilities_jankurai::cards(jankurai));
    cards.extend(super::capabilities_jekko::cards(jekko));
    cards.extend(super::capabilities_edge::cards(jailgun.health, veox));
    cards
}
