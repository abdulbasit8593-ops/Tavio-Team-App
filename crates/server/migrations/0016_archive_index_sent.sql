-- The Drive archive's `_index` sheet holds exactly one row per video; its last column is the video's short id.
-- `index_sent_at`: when a row of this video was last sent to the sheet. From then on the sheet may hold it (Google can
-- store a row whose answer is lost), so a later try, and the video's new archive after the sweep found its Drive copy
-- gone, looks the row up by the short id and writes over it instead of adding a second one. NULL: no row was ever sent,
-- and the first try adds its row without reading the sheet. Written before the row is sent, with the job's lease token
-- (like the queue's state 5), and never cleared. This migration adds one column and changes nothing else.
ALTER TABLE archive_jobs ADD COLUMN index_sent_at timestamptz;
