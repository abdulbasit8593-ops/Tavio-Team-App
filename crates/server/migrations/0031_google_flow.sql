-- Version 2: Google Flow as a way of making without a key (2026-11-25). Everything here only adds.

-- Where a model is made: '' = with its API (a key of the team), 'flow' = with Google Flow on the laptop of the person
-- who makes it (the Google Flow helper, docs/v2/FLOW.md). Only a model Google Flow can make is ever set to 'flow'
-- (`takes_providers::flow::TWINS`), and it counts only while the team's Google Flow option is switched on.
ALTER TABLE models ADD COLUMN made_with text NOT NULL DEFAULT '' CHECK (made_with IN ('', 'flow'));

-- The team's Google Flow option is one row of `provider_accounts` with provider 'flow': no key (an empty sealed
-- text), no address, no price. Its `enabled` is the managers' switch. There is at most one.
CREATE UNIQUE INDEX provider_accounts_one_flow ON provider_accounts (provider) WHERE provider = 'flow';
