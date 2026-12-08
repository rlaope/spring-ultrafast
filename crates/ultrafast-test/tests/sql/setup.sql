-- Run in the session's temporary schema, never in public.
CREATE TEMP TABLE fixtures (name TEXT PRIMARY KEY);
INSERT INTO pg_temp.fixtures VALUES ($value$semicolon; in a literal$value$);
