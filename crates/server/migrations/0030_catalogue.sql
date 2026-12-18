-- Version 2: the provider's own list of models becomes the team's list (2026-11-24). Everything here only adds.

-- A model's row now also says who made the model, where its row comes from (`builtin`: one of the models this build
-- describes itself, whose manifest is never overwritten; `catalogue`: made from a provider's list and brought up to
-- date with it), why it cannot be used yet (plain words for managers; NULL: it can), which of its ways of making the
-- form leaves out and why, whether a provider still offers it, and when it arrived. Nothing is ever erased: a model
-- no provider lists any more stays, marked `offered = false`.
ALTER TABLE models ADD COLUMN maker text NOT NULL DEFAULT '';
ALTER TABLE models ADD COLUMN source text NOT NULL DEFAULT 'builtin' CHECK (source IN ('builtin', 'catalogue'));
ALTER TABLE models ADD COLUMN unusable text;
ALTER TABLE models ADD COLUMN left_out jsonb NOT NULL DEFAULT '[]';
ALTER TABLE models ADD COLUMN offered boolean NOT NULL DEFAULT true;
ALTER TABLE models ADD COLUMN arrived_at timestamptz;
UPDATE models SET arrived_at = updated_at;
ALTER TABLE models ALTER COLUMN arrived_at SET DEFAULT now();
ALTER TABLE models ALTER COLUMN arrived_at SET NOT NULL;

-- A provider's price of a model now also holds how a request for the model is written for that provider (`spec`,
-- read by its adapter; NULL: the adapter has a builder of its own), whether the provider still offers the model, and
-- whether the row comes from the provider's own list (`from_list`: then every refresh of the list writes it again,
-- and nobody types it). The provider stays a property of the price and of the route, never of the model.
ALTER TABLE price_table ADD COLUMN spec jsonb;
ALTER TABLE price_table ADD COLUMN offered boolean NOT NULL DEFAULT true;
ALTER TABLE price_table ADD COLUMN from_list boolean NOT NULL DEFAULT false;

-- When a manager last looked at the list of models: a model that arrived after it is "New" for that manager.
ALTER TABLE users ADD COLUMN models_seen_at timestamptz;

-- Every reading of a provider's list: when, who asked (NULL: the server itself, at start or once a day), whether it
-- worked, and what changed (`summary`: how many models are new, no longer offered, back, changed, with new prices).
CREATE TABLE catalogue_refreshes (
  id bigserial PRIMARY KEY,
  at timestamptz NOT NULL DEFAULT now(),
  by_user uuid REFERENCES users,
  ok boolean NOT NULL,
  summary jsonb NOT NULL DEFAULT '{}'
);
