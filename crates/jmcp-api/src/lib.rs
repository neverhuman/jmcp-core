mod jitux;
mod jitux_live_cards;
#[cfg(test)]
mod jitux_tests;
mod routes;
mod routes_actions;
mod routes_agents;
mod routes_approvals;
mod routes_control_plane;
mod routes_extra;
mod routes_finetune;
mod routes_fleet_board;
mod routes_fleet_board_support;
mod routes_jailgun;
mod routes_reachability;
mod routes_runtime;
mod routes_toolplane;
mod routes_voice;
mod routes_voice_brain;
mod universe;
mod universe_helpers;
mod universe_scoring;

#[cfg(test)]
mod tests;

pub use routes::router;
