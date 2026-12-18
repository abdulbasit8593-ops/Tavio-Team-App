-- Version 2: an update that cannot be put off for ever. The owner says "everyone must be on version X or newer by a
-- moment". From that moment the server refuses every app and every `takes` that names an older version, or none.

-- Every set and every clear is a row of its own, so nothing is ever erased: the newest row (the highest id) is what
-- holds now. A clear is a row with no version and no moment. `set_by` is the owner who did it.
CREATE TABLE update_deadlines (
  id bigserial PRIMARY KEY,
  min_version text,
  deadline timestamptz,
  set_by uuid REFERENCES users,
  set_at timestamptz NOT NULL DEFAULT now(),
  CHECK ((min_version IS NULL) = (deadline IS NULL))
);
