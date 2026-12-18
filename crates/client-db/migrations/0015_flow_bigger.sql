-- Google Flow, round two (docs/v2/BUILD.md, "Google Flow, round two"). A take this laptop made with Google Flow keeps
-- Flow's own ids, so the same picture or video can be fetched from Google Flow again in a bigger size ("Get in 4K"),
-- also after the helper has forgotten the take. NULL for every take that was not made with Google Flow on this laptop.
ALTER TABLE generations ADD COLUMN flow_take TEXT;
ALTER TABLE generations ADD COLUMN flow_project TEXT;
ALTER TABLE generations ADD COLUMN flow_media TEXT;
-- The bigger files fetched so far, saved beside the original in the project's folder: a JSON object from the size to
-- the file, for example {"4k": "D:\...\2026-11-25_1412_g12_4K.jpg"}.
ALTER TABLE generations ADD COLUMN big_files TEXT;
