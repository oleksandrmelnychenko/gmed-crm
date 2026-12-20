-- Medical imaging (CT, MRI, X-ray) kept with the patient. One examination is hundreds of
-- small DICOM files, so it is stored as study -> series -> image rows instead of as
-- documents: the documents list stays readable and each image file stays under the
-- upload limit and is sealed like any other patient file.
-- Staff see every study of a patient they may open; the patient sees a study once staff
-- tick it for them, or when they uploaded it themselves. The same examination uploaded by
-- staff and by the patient is kept as two studies, so a patient upload never opens images
-- staff have not released, and staff images never slip into a study the patient already sees.

CREATE TABLE imaging_studies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    patient_id UUID NOT NULL REFERENCES patients(id) ON DELETE CASCADE,
    study_instance_uid TEXT NOT NULL,
    study_date DATE,
    description TEXT,
    institution TEXT,
    source TEXT NOT NULL CHECK (source IN ('staff', 'patient')),
    uploaded_by UUID REFERENCES users(id) ON DELETE SET NULL,
    patient_visible BOOLEAN NOT NULL DEFAULT FALSE,
    patient_visible_changed_at TIMESTAMPTZ,
    patient_visible_changed_by UUID REFERENCES users(id) ON DELETE SET NULL,
    instance_count INTEGER NOT NULL DEFAULT 0,
    total_bytes BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (patient_id, study_instance_uid, source)
);

CREATE INDEX imaging_studies_patient_idx ON imaging_studies (patient_id, study_date DESC);

CREATE TABLE imaging_series (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    study_id UUID NOT NULL REFERENCES imaging_studies(id) ON DELETE CASCADE,
    series_instance_uid TEXT NOT NULL,
    series_number INTEGER,
    modality TEXT,
    description TEXT,
    body_part TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (study_id, series_instance_uid)
);

CREATE TABLE imaging_instances (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    study_id UUID NOT NULL REFERENCES imaging_studies(id) ON DELETE CASCADE,
    series_id UUID NOT NULL REFERENCES imaging_series(id) ON DELETE CASCADE,
    sop_instance_uid TEXT NOT NULL,
    instance_number INTEGER,
    storage_key TEXT NOT NULL,
    file_size BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The image's own identifier: sending a disc twice, or resuming a broken upload,
    -- must not store the same image again.
    UNIQUE (study_id, sop_instance_uid)
);

CREATE INDEX imaging_instances_series_idx ON imaging_instances (series_id, instance_number);
