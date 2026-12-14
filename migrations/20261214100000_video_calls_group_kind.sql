-- Video calls, part 2 (spec 2026-12-13-video-calls-design.md, «Доповнення
-- 14.12.2026: меню «Видеозвонки» і конференції», «Вид розмови»): a call of
-- three to six people is a conference, kind `group`. The column check of
-- 20261213200000_video_calls.sql was created without a name; Postgres named it
-- `video_calls_kind_check`. Only the allowed values change; existing rows
-- (`direct`) satisfy the new check.

ALTER TABLE video_calls DROP CONSTRAINT IF EXISTS video_calls_kind_check;
ALTER TABLE video_calls
    ADD CONSTRAINT video_calls_kind_check CHECK (kind IN ('direct', 'appointment', 'group'));
