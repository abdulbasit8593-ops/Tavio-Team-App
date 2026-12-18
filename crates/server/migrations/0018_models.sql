-- Version 2, step S1: models as data. One row per model: its manifest (the JSON shape of `takes_core::manifest::Manifest`),
-- the type of generation it makes (`video` or `image`), whether managers have it switched on, and their limit on its
-- settings: `allowed` is `{"<parameter id>": [allowed values]}`, and a parameter that is absent allows everything. The
-- server puts every built-in model in at start when its row is missing and never overwrites a row. Which provider
-- accounts serve a model stays in `model_policy`. Nothing here is sent to an editor's app as it is: editors get each
-- model cut down to what `allowed` leaves, and no `seq` trigger watches this table.
CREATE TABLE models (
  id text PRIMARY KEY,
  label text NOT NULL,
  kind text NOT NULL,
  manifest jsonb NOT NULL,
  enabled boolean NOT NULL DEFAULT true,
  allowed jsonb NOT NULL DEFAULT '{}',
  updated_by uuid REFERENCES users,
  updated_at timestamptz NOT NULL DEFAULT now()
);
