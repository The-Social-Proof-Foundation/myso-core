ALTER TABLE composition_analysis_records
    DROP COLUMN IF EXISTS contains_unresolved_assets,
    DROP COLUMN IF EXISTS contains_derivatives;
