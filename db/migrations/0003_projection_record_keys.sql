-- JMCP SQLite store migration 0003.
-- Projection record families can reuse stable domain ids. Keep the existing
-- tables in place and let the application write composite record keys into the
-- existing id column instead of rebuilding SQLite tables in a migration.

create index if not exists idx_control_plane_records_kind_updated
on control_plane_records (kind, updated_at desc);

create index if not exists idx_toolplane_records_kind_updated
on toolplane_records (kind, updated_at desc);
