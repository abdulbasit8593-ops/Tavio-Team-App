-- Version 2: a forgotten password, and a password for a person who has none (they joined with Google). A manager makes
-- a reset link for the person; it works once, within 24 hours, and whoever uses it chooses the person's new password.

-- Only the SHA-256 of the link's secret is kept, as an invite's. Nothing is ever erased: a link that was used keeps
-- `used_at`, and one that was taken back, or ended by a newer link for the same person, keeps `revoked_at`. A person
-- has at most one link that can still be used.
CREATE TABLE password_resets (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE,
  user_id uuid NOT NULL REFERENCES users,
  created_by uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(),
  expires_at timestamptz NOT NULL,
  used_at timestamptz,
  revoked_at timestamptz
);
CREATE INDEX password_resets_user ON password_resets (user_id);
