mod jitux;
#[cfg(test)]
mod jitux_tests;
mod routes;
mod routes_actions;
mod routes_approvals;
mod routes_control_plane;
mod routes_extra;
mod routes_fleet_board;
mod routes_fleet_board_support;
mod routes_jailgun;
mod routes_runtime;
mod routes_toolplane;
mod universe;
mod universe_helpers;
mod universe_scoring;

#[cfg(test)]
mod tests;

pub use routes::router;
