-- A request the editor cancelled here while it was on its way to the server (`mark_sent` found it cancelled): its copy
-- on the server is still to be cancelled. The mark stays until the server answers about that cancel, also across a
-- restart. Its tries are spaced with the outbox's own `tries` and `next_try_at` (the send is over by then).
ALTER TABLE outbox ADD COLUMN cancel_pending INTEGER NOT NULL DEFAULT 0;
CREATE INDEX outbox_cancel_pending ON outbox(next_try_at) WHERE cancel_pending = 1;
