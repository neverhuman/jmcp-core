-- JMCP SQLite store migration 0002.
-- Optional full-text index for memory search. jmcp-store treats this migration
-- as optional so runtimes built without SQLite FTS5 still start and replay.

create virtual table if not exists memory_records_fts
using fts5(id unindexed, lesson, scope, state);
