-- PostCompositionAnalyzedEvent now carries the badge flags; iOS shows "review pending"
-- from contains_unresolved_assets without needing a revenue manifest.
ALTER TABLE composition_analysis_records
    ADD COLUMN IF NOT EXISTS contains_derivatives BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS contains_unresolved_assets BOOLEAN NOT NULL DEFAULT FALSE;
