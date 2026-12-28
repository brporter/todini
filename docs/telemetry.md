# Application telemetry

## Summary

Send metrics and traces to an OpenTelemetry collector. Check the heartbeat
and a request trace before enabling optional browser reports. Supply your
own collector and dashboard.

## Setup

Pass these settings to the app and restart it. Replace `collector` with a
host the app can reach.

```dotenv
TODINI_OTEL_ENABLED=1
OTEL_EXPORTER_OTLP_ENDPOINT=http://collector:4318
TODINI_OTEL_ENVIRONMENT=production
TODINI_BROWSER_TELEMETRY=0
```

Use an HTTP or HTTPS origin without credentials, path, query or fragment.
The server defaults to `http://127.0.0.1:4318` and appends `/v1/metrics`
and `/v1/traces` for binary OTLP over HTTP. It identifies itself as
`todini-api`. Set the environment to `production` or `test`. Other values
select `development` (`backend/src/telemetry.rs:56-84,127-172`).

## Delivery checks

1. Request `/api/session`. Find the response’s `X-Request-ID` in the trace
   store (`backend/src/telemetry/http.rs:195-198,285-301`). Keep IDs out of metric labels.
2. Check that `todini_telemetry_heartbeat` advances. The server defaults to
   15 seconds between metric exports and two seconds between trace batches
   (`backend/src/telemetry.rs:174-205`). If export fails, check app logs
   and collector connectivity. The server can run without telemetry.
3. Set `TODINI_BROWSER_TELEMETRY=1`, restart and reload. Check
   `browserTelemetry` in `/api/session`. The server requires successful
   exporter setup (`backend/src/main.rs:226-239`, `backend/src/auth.rs:260-270`).
4. Edit a task. Look for a `204` response to `POST /api/telemetry/browser`.
   The browser sends each batch once without credentials, normally every
   15 to 16 seconds (`src/telemetry.js:97-150`). A `404` indicates disabled
   reporting, `403` a failed origin or authorization check and `429` a rate
   limit (`backend/src/telemetry/browser.rs:153-180,212-222`).

## Metrics

The tables use the names Todini sends to the collector. Downstream systems
may add unit or counter suffixes. See `backend/src/telemetry/metrics.rs:73-139`.

### Server requests

Count responses separately from cancellations. Request duration measures
time to response headers. Use the unmeasured count to check gaps in body
sizes (`backend/src/telemetry/http.rs:138-147,211-239,331-355`).
Track individual phases separately (`backend/src/telemetry/spans.rs:258-263`).

| Instrument | Unit | Labels |
| --- | --- | --- |
| `todini_http_requests` | responses | traffic, route, method, status |
| `todini_http_duration` | seconds | traffic, route |
| `todini_http_cancelled` | cancellations | traffic |
| `todini_http_request_body`, `todini_http_response_body` | bytes | operation, result |
| `todini_http_body_unmeasured` | bodies | operation, direction, reason |
| `todini_phase_duration` | seconds | phase |

### Actions and mail

Only successful actions contribute processing times. A single change can
affect several items (`backend/src/telemetry/activity.rs:73-106`). Mail
results track the provider request, so check delivery separately
(`backend/src/telemetry/mail.rs:37-65,73-95`).

| Instrument | Unit | Labels |
| --- | --- | --- |
| `todini_operations` | actions | operation, scope, outcome |
| `todini_mutations_committed` | changes | operation, scope |
| `todini_operation_items` | items | operation |
| `todini_operation_duration` | seconds | operation, scope |
| `todini_operation_phase_duration` | seconds | operation, phase |
| `todini_mail_attempts` | attempts | provider, kind |
| `todini_mail_results` | results | provider, outcome |

### Browser reports

Reports can go missing. Browser counts cover JavaScript activity while the
server also sees native requests and navigations. Compare trends separately
(`backend/src/telemetry/browser.rs:141-148,191-222`).

| Instrument | Unit | Labels |
| --- | --- | --- |
| `todini_browser_attempts` | attempts | operation |
| `todini_browser_results` | results | operation, outcome |
| `todini_browser_batches` | batches | result |
| `todini_browser_duration` | seconds | phase |
| `todini_browser_interactions` | interactions | operation |

### Accounts and freshness

These instruments have no labels. Each replica reads the same signup total
every 15 seconds. Avoid summing replicas. Todini omits the total after 60
seconds without a successful refresh (`backend/src/telemetry/metrics.rs:56-70,116-139`).

| Instrument | Unit |
| --- | --- |
| `todini_account_signups` | provider accounts created since counting began (`backend/migrations/0008_admin_telemetry.sql:3-18`) |
| `todini_signup_refresh` | Unix seconds at last successful read |
| `todini_telemetry_heartbeat` | Unix seconds at collection |
