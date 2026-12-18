-- Version 2, step P1: Kling 4.0 and the picture models (Nano Banana 2.1, Seedream 5.5) beside Seedance 2.5.

-- What a price row's figures are for. `per_second` (every row so far): `usd_per_second` is USD per second of output by
-- size and `video_input` USD per second of input video by size. `per_image` (a picture model): `usd_per_second` is USD
-- per picture made, by size, and `video_input` USD per input picture, by size (empty: input pictures cost nothing).
ALTER TABLE price_table ADD COLUMN unit text NOT NULL DEFAULT 'per_second' CHECK (unit IN ('per_second','per_image'));

-- A picture's result has a third kind of file beside its original and its poster: `picture`, the picture to look at
-- (a WebP, its long side at most 2048 px). It has no proxy and no preview.
ALTER TABLE outputs DROP CONSTRAINT outputs_kind_check;
ALTER TABLE outputs ADD CONSTRAINT outputs_kind_check CHECK (kind IN ('original','proxy','preview','poster','last_frame','picture'));
