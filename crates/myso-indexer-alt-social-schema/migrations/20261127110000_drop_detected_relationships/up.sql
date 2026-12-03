-- PoC registration now decides lineage automatically, so detected-relationship
-- proposals (propose/accept/reject) no longer exist on chain.
DROP TABLE IF EXISTS detected_asset_relationships;
