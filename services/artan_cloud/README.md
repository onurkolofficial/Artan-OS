# Artan Cloud — OTA System Updates, Application Store & Developer Portal

Zero-dependency Python 3 + SQLite3 HTTP service built for **Google Cloud Run** (`*.run.app` / custom domain) and local **QEMU** testing.

## Endpoints

| Route | Purpose |
|---|---|
| `GET /healthz` | Cloud Run health check |
| `GET /store` · `GET /developer` | Built-in Web Store & Developer Console UI |
| `GET /v1/updates/manifest?channel=stable&version=<ver>` | Serves Ed25519-signed `manifest.cfg` (`ARTAN-UPDATE-ED25519-V1`) |
| `GET /v1/updates/check?channel=stable&version=<ver>` | JSON update status summary |
| `GET /v1/updates/packages/<channel>/<file>.artupd` | Streams signed `.artupd` package (`Range` + optional `CDN_BASE_URL` redirect) |
| `GET /v1/store/catalog?q=&category=&developer=&format=kv\|json` | Public Store app catalog |
| `GET /v1/store/apps/<app_id>?format=kv\|json` | App detail, releases, SHA-256 & Ed25519 signature status |
| `GET /v1/store/developers` · `GET /v1/store/developers/<handle>` | Developers directory & public Developer Profile Page |
| `GET /v1/store/packages/<app_id>/<version>.artapp` | Streams `.artapp` binary & increments download counter |
| `GET /v1/store/icons/<app_id>.png` | Extracted embedded PNG app icon |
| `POST /v1/dev/register` · `POST /v1/dev/login` · `POST /v1/dev/logout` | Developer account auth (PBKDF2-SHA256 + Bearer token) |
| `GET /v1/dev/me` · `POST /v1/dev/profile` · `GET /v1/dev/apps` | Developer profile & owned apps management |
| `POST /v1/dev/apps/publish` | Uploads & validates `.artapp` container, extracts manifest/icon, publishes to Store |
| `POST /v1/dev/apps/<app_id>/update` · `/unpublish` · `DELETE /v1/dev/apps/<app_id>` | Manage published apps |

## Deploy to Google Cloud Run

```bash
gcloud run deploy artan-cloud \
  --source services/artan_cloud \
  --region europe-west1 \
  --allow-unauthenticated
```

For persistent production Store data on Cloud Run, mount a persistent Cloud Storage FUSE volume at `/app/data` (or point `CDN_BASE_URL` to Cloudflare R2 / GCS for zero-egress package downloads).

## Configure Artan OS

```text
store config url https://<your-service>.run.app
store list
store dev register onurdev onur@artanos.org Secret1234 OnurStudio
store dev publish /Artan/Users/artan/my_app.artapp My first Artan OS app
store dev-page onurdev
store install dev.onur.myapp
```

## Production Roadmap Note — Paid Developer Enrollment
During development and preview, developer account registration (`POST /v1/dev/register`) is open and free. When Artan Store transitions to public production, a **one-time paid Developer Account enrollment / license activation** flow (similar to Google Play Console and Apple Developer Program) is planned before enabling public app publishing.

