-- What a provider charges, per model: USD per second of output by resolution, and the rate for input video seconds.
-- Routing refuses to switch a model on for a provider until it has a row here; 3b's ledger reads it.
CREATE TABLE price_table (
  provider text NOT NULL,
  model text NOT NULL,
  usd_per_second jsonb NOT NULL,
  video_input_usd_per_second numeric(12,6) NOT NULL DEFAULT 0,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (provider, model)
);
