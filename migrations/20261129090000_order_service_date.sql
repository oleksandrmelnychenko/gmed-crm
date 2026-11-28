-- Owner decision 2026-11-28: a service marked delivered by hand (no visit,
-- no interpreter report) gets the day it was rendered from the person who
-- marks it. The invoice dates its position by that day («Datum») and counts
-- it into the «Leistungszeitraum».
--
-- NULL for everything delivered before: the day those services were marked
-- delivered is not claimed as their service day.

ALTER TABLE order_leistungen
    ADD COLUMN IF NOT EXISTS service_date DATE;

COMMENT ON COLUMN order_leistungen.service_date IS
    'Day the service was rendered, stated when it is marked delivered by hand (Europe/Berlin).';
