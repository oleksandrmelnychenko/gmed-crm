-- «Подтверждён» means the clinic confirmed this slot (owner rule, QA
-- 2026-11-30 D-6): a confirmed visit moved to another day, time, clinic or
-- doctor is planned again. The status guard keeps refusing every other step
-- backwards and every reopening of a completed or cancelled visit; only
-- confirmed -> planned in the same update that moves the visit passes.
CREATE OR REPLACE FUNCTION enforce_appointment_terminal_status_transition()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.status IS NOT DISTINCT FROM OLD.status THEN
        RETURN NEW;
    END IF;

    IF OLD.status = 'confirmed'
       AND NEW.status = 'planned'
       AND (
            NEW.date IS DISTINCT FROM OLD.date
            OR NEW.end_date IS DISTINCT FROM OLD.end_date
            OR NEW.time_start IS DISTINCT FROM OLD.time_start
            OR NEW.time_end IS DISTINCT FROM OLD.time_end
            OR NEW.provider_id IS DISTINCT FROM OLD.provider_id
            OR NEW.doctor_id IS DISTINCT FROM OLD.doctor_id
       ) THEN
        RETURN NEW;
    END IF;

    IF OLD.status IN ('completed', 'cancelled')
       OR (
            NEW.status <> 'cancelled'
            AND CASE NEW.status
                    WHEN 'planned' THEN 0
                    WHEN 'confirmed' THEN 1
                    WHEN 'in_progress' THEN 2
                    WHEN 'completed' THEN 3
                    ELSE -1
                END
                < CASE OLD.status
                    WHEN 'planned' THEN 0
                    WHEN 'confirmed' THEN 1
                    WHEN 'in_progress' THEN 2
                    WHEN 'completed' THEN 3
                    ELSE 99
                  END
       ) THEN
        RAISE EXCEPTION
            'appointment status cannot transition from % to %',
            OLD.status,
            NEW.status
            USING
                ERRCODE = '23514',
                CONSTRAINT = 'appointments_terminal_status_transition_check';
    END IF;
    RETURN NEW;
END;
$$;
