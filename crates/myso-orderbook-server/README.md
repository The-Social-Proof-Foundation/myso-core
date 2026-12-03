# Orderbook Server

The Orderbook Server is a Rust application that provides a RESTful API for the Orderbook project. It allows users to interact with the Orderbook database and retrieve information about Orderbook events.

## Health & Status Endpoints

### `/` - Health Check
Basic health check endpoint that returns HTTP 200 OK if the server is running.

```bash
curl http://localhost:9008/
```

### `/status` - Indexer Status
Returns detailed information about the indexer's health, including checkpoint lag and synchronization status.

```bash
curl http://localhost:9008/status
```

**Query Parameters:**
- `max_checkpoint_lag` (optional, default: 100) - Maximum acceptable checkpoint lag for "healthy" status
- `max_time_lag_seconds` (optional, default: 60) - Maximum acceptable time lag in seconds for "healthy" status

**Examples:**
```bash
# Use default thresholds (checkpoint_lag < 100, time_lag < 60 seconds)
curl http://localhost:9008/status

# Custom thresholds: allow up to 500 checkpoint lag and 300 seconds time lag
curl "http://localhost:9008/status?max_checkpoint_lag=500&max_time_lag_seconds=300"

# Strict thresholds: only healthy if checkpoint_lag < 10 and time_lag < 5 seconds
curl "http://localhost:9008/status?max_checkpoint_lag=10&max_time_lag_seconds=5"
```

**Example Response:**
```json
{
  "status": "OK",
  "latest_onchain_checkpoint": 12345678,
  "current_time_ms": 1732567890000,
  "earliest_checkpoint": 12345673,
  "max_lag_pipeline": "orderbook_indexer",
  "pipelines": [
    {
      "pipeline": "orderbook_indexer",
      "indexed_checkpoint": 12345673,
      "indexed_epoch": 500,
      "indexed_timestamp_ms": 1732567878000,
      "checkpoint_lag": 5,
      "time_lag_seconds": 12,
      "latest_onchain_checkpoint": 12345678
    }
  ],
  "max_checkpoint_lag": 5,
  "max_time_lag_seconds": 12
}
```

**Response Fields:**
- `status` - Overall health: `"OK"` or `"UNHEALTHY"` (based on client-provided thresholds)
- `latest_onchain_checkpoint` - Latest checkpoint on the blockchain
- `current_time_ms` - Current server timestamp
- `earliest_checkpoint` - The lowest checkpoint across all pipelines (useful for alerting)
- `max_lag_pipeline` - Name of the pipeline with the highest checkpoint lag (useful for alerting)
- `pipelines` - Array of per-pipeline details
- `max_checkpoint_lag` - Maximum checkpoint lag across all pipelines
- `max_time_lag_seconds` - Maximum time lag in seconds across all pipelines

**Status Values:**
- `OK` - Indexer is synced and up-to-date (based on thresholds)
- `UNHEALTHY` - Indexer is behind or experiencing delays

This endpoint is useful for monitoring the indexer's synchronization status and detecting stale data.
## Trading fees

Only takers pay a fee. On each fill, the maker whose order filled is credited a share of that
fill's taker fee (70% by default; the orderbook admin can set 50%-90% per pool with
`pool::set_maker_rebate_share_admin`, starting next epoch). Makers don't stake or claim: the
credit sits in their settled balance and is withdrawn with their trade proceeds.

The rest of the fee goes straight to the payout wallet currently set on the Social
`EcosystemTreasury`, in the same transaction. Pool creation fees go to the same wallet.

- `/ecosystem_fee_payments/:pool_name` - treasury payments, from `UnrebatedFeesAccrued`
- `/maker_rebates/:pool_name/:balance_manager_id` - a maker's earned rebates in raw units per
  asset (`base`, `quote`, `myso`), totalled from the `maker_rebate` on each `OrderFilled`
- `/trade_params_updates/:pool_name` - taker fee and maker share as each epoch applied them
- `/pool_fees` - taker fee and maker share in effect for every pool, each scaled by 1e9
