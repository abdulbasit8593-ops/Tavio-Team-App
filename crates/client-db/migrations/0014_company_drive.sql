-- One company Google Drive (docs/v2/LAPTOP.md, "As built: one company Google Drive"). Nothing here holds a Google
-- sign-in: only the owner signs in to Google, and that sign-in goes to the team server at once.

-- Whether anyone who has a take's Drive link can open it (a manager let anyone with the link view the project's
-- folder). 0: the link opens only for someone signed in to the company's Google account, so the app shows the plain
-- words "In Drive" with no button.
ALTER TABLE generations ADD COLUMN drive_open INTEGER NOT NULL DEFAULT 1;

-- `drive_files.session` is now the one-time upload link the team server asked Google for; `session_until` is until
-- when Google keeps it (Unix seconds). After that a new link is asked for.
ALTER TABLE drive_files ADD COLUMN session_until INTEGER NOT NULL DEFAULT 0;

-- An upload that was under way into a person's own Drive (the first design) cannot go on: it needed that person's
-- own sign-in. Such a file starts again, into the team's Drive, at the next send. What is finished stays as it is.
UPDATE drive_files SET session = NULL, sent = 0, drive_id = NULL, link = NULL WHERE told = 0;
