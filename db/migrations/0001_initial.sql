-- JMCP SQLite store migration 0001.
-- Durable schema truth for jmcp-store. Keep this file and the embedded
-- migration list in crates/jmcp-store/src/lib.rs aligned.

create table if not exists events (
    id integer primary key autoincrement,
    aggregate_id text not null,
    event_type text not null,
    data text not null,
    created_at text not null default current_timestamp
);

create table if not exists work_orders (
    id text primary key,
    subject text not null,
    status text not null,
    data text not null,
    updated_at text not null
);

create table if not exists leases (
    work_order_id text not null,
    holder text not null,
    expires_at text not null,
    data text not null,
    updated_at text not null,
    primary key (work_order_id, holder)
);

create table if not exists approvals (
    work_order_id text not null,
    approver text not null,
    expires_at text not null,
    decision text,
    data text not null,
    updated_at text not null,
    primary key (work_order_id, approver)
);

create table if not exists approval_challenges (
    id text primary key,
    work_order_id text not null,
    approver text not null,
    channel text not null,
    target_user_id integer,
    target_chat_id integer,
    token_hash text not null unique,
    expires_at text not null,
    state text not null,
    data text not null,
    updated_at text not null
);

create table if not exists evidence (
    id integer primary key autoincrement,
    work_order_id text,
    kind text not null,
    uri text not null,
    data text not null,
    captured_at text not null
);

create table if not exists adapter_health (
    name text primary key,
    health text not null,
    endpoint text,
    data text not null,
    checked_at text not null
);

create table if not exists effect_ledger (
    id text primary key,
    work_order_id text not null,
    lease_holder text not null,
    effect_kind text not null,
    status text not null,
    data text not null,
    recorded_at text not null
);

create table if not exists control_plane_records (
    id text primary key,
    kind text not null,
    data text not null,
    updated_at text not null
);

create table if not exists toolplane_records (
    id text primary key,
    kind text not null,
    data text not null,
    updated_at text not null
);

create table if not exists replay_checkpoints (
    id text primary key,
    last_event_id integer not null,
    data text not null,
    created_at text not null
);
