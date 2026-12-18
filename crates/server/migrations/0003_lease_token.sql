-- Which worker holds a generation's lease. A claim writes a new token; every later write of that worker checks it,
-- so a worker whose lease ran out (the row was claimed again by another) changes nothing. Not seen by laptops:
-- no trigger looks at it, so it never bumps `seq`.
ALTER TABLE generations ADD COLUMN lease_token uuid;
