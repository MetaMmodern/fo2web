# First-party Umami analytics (3.5.0)

## Runtime configuration

Set these **runtime** variables on the production Raw Compose application in
Coolify, then deploy through `.github/workflows/flatout-image.yml`:

```env
UMAMI_URL=http://127.0.0.1:3100
UMAMI_WEBSITE_ID=12a59d79-c8fb-4cab-bcf7-49b0f9b8d01a
NFSU2_TRUSTED_PROXIES=10.0.1.5
```

The application points at this repository's production Compose file on master.
Coolify's deployment job reloads it from Git (`loadComposeFile(isInit: false)`)
before applying Raw Compose mode. Commit the passthrough entries in
`compose.flatout.prod.yml`; no separate console Compose override is needed.
Keep the runtime values in Coolify and preserve the existing Raw Compose mode.

The third variable is the server's existing proxy-trust option, now passed
through Compose. On inspection Traefik's route to `10.0.0.1` uses source
`10.0.1.5`; verify this again if Coolify recreates the proxy. Trust only its
actual address, not the whole private network. Traefik must not enable
`forwardedHeaders.insecure`; its current command does not enable it.
The existing host-network HTTP port must remain protected from public access.

Both Umami variables are optional; missing/invalid values disable analytics.
The URL must be an HTTP(S) origin without credentials, query, fragment or path.
Configuration is parsed at server startup, not image build time. Only the
public Website ID (or null) is returned by `/metrics/config.json`; the internal
URL never reaches frontend configuration. There was no general runtime page
configuration endpoint: `/game.json` describes the mounted WASM. Analytics uses
its own small no-store configuration response so pageviews do not depend on
WASM/asset availability and existing WASM metadata/offline behavior is unchanged.

Leave `UMAMI_URL` and `UMAMI_WEBSITE_ID` unset on the **separate staging
resource** and locally. Staging Compose accepts explicit opt-in values but
does not inherit production settings.

No Umami/network/firewall/Traefik changes are made. The current Umami container
has neither `CLIENT_IP_HEADER` nor `TRUSTED_PROXIES` set. In 3.5.0 the default
header scan accepts our clean single-entry `X-Forwarded-For`. No additional
Umami configuration is required with these defaults. If an operator later
configures a different custom IP header or puts another HTTP proxy between
Rust and Umami, set **`CLIENT_IP_HEADER=x-forwarded-for`** in Umami (and verify
that hop preserves it); do not silently switch to trusting arbitrary headers.

## Routes and limits

* `GET /metrics.js` fetches the official `/script.js`, validates its JavaScript
  content type, preserves cache metadata/validators, and revalidates its bounded
  in-memory cache after 60 seconds. Browser conditional requests are supported.
  It forwards none of Umami's CSP/CORS/cookie/management headers.
* `POST /metrics/api/send` forwards only `type=event` payloads for this Website
  ID, unchanged. It rejects identification and server API override fields
  (`ip`, `userAgent`, `id`, etc.). It preserves successful/validation statuses,
  JSON body and the tracker's `x-umami-cache` token header. Upstream redirects
  and 5xx bodies are replaced with generic 502 errors, not infrastructure details.
* Collection is always no-store; neither endpoint is cached by the service
  worker. POSTs are never retried. Upstream redirects/environment proxy settings
  are disabled. There are no arbitrary destinations, path forwarding, API keys
  or dashboard routes.
* One shared HTTP client: 1 s connect / 3 s upstream timeout (4 s total route
  deadline including body/cache wait), 16 simultaneous
  analytics requests, 16 KiB request/collection-response and 512 KiB script
  limits. The existing per-client/site request budgets also apply; collection
  reuses the existing token bucket (burst 30, refill 1/s per client, twice per
  site). No analytics payload/IP logging or background heartbeat is added.
* The visitor IP comes exclusively from existing `client_ip()` logic:
  socket peer unless explicitly trusted; otherwise rightmost untrusted XFF hop.
  Rust constructs a **new single-IP XFF**, never relays the browser's raw chain,
  and sends the original User-Agent. Other IP headers, cookies, authorization,
  Origin, Referer and application headers are not forwarded.

## Frontend and events

The official script is async/deferred, loaded once only when configured.
Its host URL is the absolute same-origin `/metrics`, to which 3.5.0 appends
`/api/send`. The existing `script-src 'self'; connect-src 'self'` policy
already allows both endpoints; no CSP weakening is needed.

Normal pageviews/path changes remain automatic. Custom events:

| Event | Hook |
|---|---|
| `play_clicked` | Actual accepted Play/Enter/controller activation, before version/reload decisions |
| `game_loading_started` | Each automatic/retried WASM load, then each subsequent launch of the already-loaded module |
| `game_loaded` | Input mailbox validated and claimed **and** first actual game frame completed on the GPU; never module compilation/process creation alone |
| `game_loading_failed` | WASM fetch/compile failure, launch exception, or game exit/fatal graphics failure before readiness |
| `multiplayer_connected` | First successful `/lan` welcome/virtual-address handshake per session (`NetLink.online`), not socket opening/menu entry/reconnection |

The `game_loaded` signal means the game runtime has graphics and can accept
input, **not** that a race has started, or that every asset has been downloaded.
First-frame notification only resolves a one-shot lifecycle callback;
analytics is sent from session code, not a render-loop reporting path.

The initial loading attempt starts with the application's existing automatic
WASM preload, and remains open until Play initializes graphics/input. Its
wall-clock `loading_time_ms` therefore **includes the visitor's time waiting
before Play**; do not interpret this as download speed or engine-only startup
time. Later launches measure from actual launch preparation. Each attempt has
at most one terminal event, even if exit/failure callbacks arrive after success.
Closing a page without playing does not fabricate a failure or a successful
load. `cached`, when available, describes the **WASM transfer**, not all assets.
`release` uses the existing WASM revision, and `renderer` is the actual WebGPU
backend. Categories/properties are bounded and contain no raw exception text.

Race start/finish are **not implemented**: the FlatOut status reader's driving
and pause indicators are heuristics, and the inherited NFS free-roam/lobby
protocol is not a reliable FlatOut race completion signal. A future integration
needs explicit FlatOut race-start and result-committed notifications that
distinguish restart/abandon/finish; it must not infer them from frames or menus.
The switch handshake measures backend multiplayer connectivity, not successful
joining of a particular OpenSpy race.

DNT, Global Privacy Control and the existing Umami `localStorage["umami.disabled"]`
opt-out prevent script loading and events. Storage access denied fails closed.
The helper rechecks preferences before every custom event and the official
`beforeSend` hook rechecks them for automatic pageviews too. Pending events
are memory-only (24 maximum, expire after script/config failure or 10 s);
tracking exceptions and rejected promises are swallowed. No replay, automatic
error collection, web-vitals stream, identity, salt, player data or SDK is used.
Search/hash are excluded; the before-send hook additionally reduces page URLs
to path only and referrers to origin only (no credentials/path/query/hash).
Explicit privacy choices/blockers are not circumvented.

## Verification / release checklist

Focused checks (from `recomp/web`, or `server-rs` for Cargo):

```sh
npm run check
npm run build
node --test test/analytics.test.mjs test/app-session.test.mjs
cargo test -p nfsu2-server --bin nfsu2-server app::metrics::tests
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all -- --check
```

There is no frontend lint script in package.json. Workspace formatting/lint
may report pre-existing unrelated issues; do not reformat the engine/server
wholesale. Docker build requires a running daemon:

```sh
docker build -f recomp/web/server-rs/Dockerfile -t flatout-analytics-check recomp
```

Push the reviewed commit to master; the existing Actions job builds the
multiarch image and invokes the existing Coolify deploy webhook. Do not change
the WASM release, mounts, release.json, network mode or ports. Confirm the job
and actual running OCI revision, not just webhook acceptance.

After production deploy:

1. Confirm container health, `/` and `/game.json`, and unchanged WASM revision.
2. Fetch `/metrics/config.json`: production Website ID, staging null.
3. Fetch `/metrics.js`: JavaScript/200; matching ETag request: 304; no internal
   addresses or upstream security headers.
4. One real visitor run: browser Network shows only
   `https://flatout2.online/metrics.js` and
   `https://flatout2.online/metrics/api/send` (plus same-origin config).
   Check JSON response has `cache`, later requests carry `x-umami-cache`, CSP
   is clean, pageview/custom events appear in Umami. Avoid repeated synthetic
   production events.
5. Verify intended IP selection with the confirmed proxy route and one
   controlled non-production collector receiving the clean XFF/User-Agent;
   never add production visitor-IP logging. Dashboard country/session data
   alone is not proof of the exact IP. Confirm actual production collection
   reaches Umami with the intended header policy.
6. Check tracker blocked/Umami unavailable/offline/DNT/GPC do not prevent Play.
   Per repository policy **do not drive automated gameplay QA**; the user
   performs the one real launch/race run and shares results. Unit tests cover
   disabled/failing proxy, helper and lifecycle behavior without running a game.

References inspected: tagged upstream
[`src/tracker/index.ts`](https://github.com/umami-software/umami/blob/v3.5.0/src/tracker/index.ts),
[`src/lib/ip.ts`](https://github.com/umami-software/umami/blob/v3.5.0/src/lib/ip.ts),
[`src/lib/detect.ts`](https://github.com/umami-software/umami/blob/v3.5.0/src/lib/detect.ts),
[`src/app/api/send/route.ts`](https://github.com/umami-software/umami/blob/v3.5.0/src/app/api/send/route.ts),
and [tracker configuration](https://docs.umami.is/docs/tracker-configuration).
The running 3.5.0 script was also checked for `/api/send`, before-send support,
cache-token support and absence of internal addresses.
