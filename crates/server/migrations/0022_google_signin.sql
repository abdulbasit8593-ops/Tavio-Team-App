-- Version 2: sign in with Google. A person is still found by their email address (any case); nothing here changes who
-- may sign in. `google_sub` is Google's own id of the Google account that last signed in as this person (NULL: never
-- with Google): the People page says "Google" for such a person, and it is the proof that the address is theirs.
-- A person who joined with Google has no password (`password_hash` is NULL, as the column always allowed).
ALTER TABLE users ADD COLUMN google_sub text;
