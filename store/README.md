# Artan OS GitHub Store & OTA Distribution Repository (`store/`)

Zero-cost, serverless distribution for **Artan OS Application Store** and **Signed OTA System Updates** powered by **GitHub Pages + GitHub Releases + GitHub Actions**.

- **Static Endpoint (GitHub Pages):** `https://onurkolofficial.github.io/Artan-OS`
- **Binary Assets (GitHub Releases):** `https://github.com/onurkolofficial/Artan-OS/releases/download/<tag>/<file>`

---

## 1. Enable GitHub Pages (One-Time Setup)

1. Push this repository to GitHub (`main` branch).
2. Open **Repository Settings → Pages** (`https://github.com/onurkolofficial/Artan-OS/settings/pages`).
3. Under **Build and deployment → Source**, choose **GitHub Actions**.
4. The workflow `.github/workflows/deploy-pages.yml` runs automatically on pushes to `store/**` (or manually via **Actions → Deploy Artan Store & OTA Pages → Run workflow**) and publishes `https://onurkolofficial.github.io/Artan-OS`.

---

## 2. Publish Store Applications (`.artapp`)

1. Build your `.artapp` package(s):
   ```powershell
   python scripts/build-app.py apps/artan_calculator --release
   ```
2. Create a GitHub Release (for example, tag `store-v1`) and upload the `.artapp` file(s) from `build/apps/` as release assets.
3. Sync metadata, SHA-256, Ed25519 signature status, and embedded PNG icons into `store/apps.json`:
   ```powershell
   python scripts/build-github-repo.py --sync-apps-dir build/apps --release-tag store-v1
   ```
4. Commit and push `store/apps.json` and `store/icons/`. GitHub Actions automatically rebuilds and publishes the static Store API (`v1/store/catalog.kv`, `v1/store/apps/*.kv`, `v1/store/developers*.kv`, and the web portal).

---

## 3. Publish an OTA System Update (`.artupd`)

1. Build the Ed25519-signed `.artupd` package and `manifest.cfg` with a flat GitHub Release asset URL:
   ```powershell
   python scripts/build-update.py `
     --version 1.0.0.2702 `
     --channel stable `
     --from-build `
     --include-kernel `
     --summary "Artan OS Cumulative Update" `
     --notes "Includes Store, kernel, and stability improvements." `
     --github-release-tag os-v1.0.0.2702 `
     --out-dir store/updates
   ```
2. Create GitHub Release `os-v1.0.0.2702` and upload `store/updates/stable/artan-os-1.0.0.2702.artupd` as a release asset.
3. **Do not commit the large `.artupd` binary to Git** — delete the local `.artupd` after uploading to the Release, and commit only `store/updates/stable/manifest.cfg` and `store/updates/stable/release.json`.
4. Push to `main`. GitHub Pages immediately serves `https://onurkolofficial.github.io/Artan-OS/v1/updates/stable/manifest.cfg`.

---

## 4. Community Developer Submissions (Pull Request Flow)

External developers can publish apps to Artan Store just like Homebrew / Winget / Flathub:

1. Add your developer profile to `store/developers.json`.
2. Host your signed `.artapp` binary on a public GitHub Release.
3. Add your application entry (including `package_url`, `package_size`, `package_sha256`, `signature_status`, and optional `releases` array) to `store/apps.json`, and place an optional PNG icon at `store/icons/<app_id>.png`.
4. Open a Pull Request — `.github/workflows/validate-store-pr.yml` automatically validates all schemas and tests the static build.
