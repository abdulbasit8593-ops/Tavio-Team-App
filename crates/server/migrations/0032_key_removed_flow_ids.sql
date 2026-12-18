-- Version 2, the open gaps (2026-11-25). Everything here only adds.

-- A key that a manager removed: its secret is erased (an empty sealed text takes its place), it is switched off, it
-- leaves every model's list and every person, and it is shown on no page any more. The row stays, because the costs
-- and the history of what was made with it point at it. `removed_at` says when; NULL for every key that is there.
ALTER TABLE provider_accounts ADD COLUMN removed_at timestamptz;

-- A take that was made with Google Flow: Flow's own project and the file's id there, as the laptop that made it
-- reports them. They are no secret. Another laptop of the team, signed in to the same Google account, asks its own
-- helper for the bigger file ("Get in 2K / 4K") with them. NULL for every other take and for takes made before this.
ALTER TABLE generations ADD COLUMN flow_project text, ADD COLUMN flow_media text;
