DROP VIEW IF EXISTS spt_creator_revenue_summary;
CREATE VIEW spt_creator_revenue_summary AS
SELECT
    creator_address,
    SUM(amount) AS total_revenue,
    SUM(CASE WHEN revenue_source = 'subscription' THEN amount ELSE 0 END) AS total_subscription_revenue,
    SUM(CASE WHEN revenue_source = 'mydata' THEN amount ELSE 0 END) AS total_mydata_revenue,
    SUM(CASE WHEN revenue_source = 'spt' THEN amount ELSE 0 END) AS total_spt_revenue,
    SUM(CASE WHEN revenue_source = 'tips' THEN amount ELSE 0 END) AS total_tips_revenue,
    COUNT(*) AS total_transactions,
    COUNT(DISTINCT payer_address) AS total_unique_payers,
    MAX(amount) AS largest_single_transaction,
    COUNT(DISTINCT DATE(time)) AS active_days,
    MAX(time) AS last_revenue_date
FROM unified_revenue
WHERE time >= NOW() - INTERVAL '30 days'
GROUP BY creator_address
ORDER BY total_revenue DESC;

DROP VIEW IF EXISTS revenue_dashboard_24h;
CREATE VIEW revenue_dashboard_24h AS
SELECT
    revenue_source,
    SUM(amount) AS total_revenue_24h,
    COUNT(*) AS total_transactions_24h,
    COUNT(DISTINCT creator_address) AS unique_creators_24h,
    COUNT(DISTINCT payer_address) AS unique_payers_24h,
    MAX(amount) AS largest_transaction_24h,
    AVG(amount) AS avg_transaction_amount
FROM unified_revenue
WHERE time >= NOW() - INTERVAL '24 hours'
GROUP BY revenue_source
ORDER BY total_revenue_24h DESC;

ALTER TABLE unified_revenue DROP CONSTRAINT IF EXISTS unified_revenue_revenue_source_check;
ALTER TABLE unified_revenue ADD CONSTRAINT unified_revenue_revenue_source_check
    CHECK (revenue_source IN (
        'subscription', 'mydata', 'spt', 'tips', 'posts', 'messaging', 'username_marketplace'
    ));
