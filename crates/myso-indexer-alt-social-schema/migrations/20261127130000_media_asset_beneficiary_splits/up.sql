ALTER TABLE media_assets
    ADD COLUMN IF NOT EXISTS beneficiary_splits JSONB;
