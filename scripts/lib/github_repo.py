"""Zero-dependency static GitHub Pages generator & validator for Artan OS Store and OTA Updates.

Reads declarative metadata from ``store/developers.json``, ``store/apps.json``,
optional icons in ``store/icons/``, and optional signed OTA manifests in
``store/updates/<channel>/``, and emits the complete static API + Web Portal
under ``dist/gh-pages/`` (compatible with ``kernel/src/store.rs`` and
``kernel/src/update.rs``).
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import shutil
import struct
import sys
from typing import Any, Dict, List, Optional, Sequence, Tuple
from urllib.parse import quote
import zlib

REPO_ROOT = Path(__file__).resolve().parent.parent.parent

PS_FLAG_ALIASES: Dict[str, str] = {
    "-storedir": "--store-dir",
    "-outdir": "--out-dir",
    "-repo": "--repo",
    "-syncappsdir": "--sync-apps-dir",
    "-releasetag": "--release-tag",
    "-developer": "--developer",
    "-validateonly": "--validate-only",
    "-help": "--help",
    "-?": "--help",
}

ARTAPP_MAGIC = b"ARTAPP\x00\x01"
ARTAPP_HEADER_SIZE = 32
ARTAPP_SECTION_SIZE = 32
SECTION_MANIFEST = 1
SECTION_ELF64 = 2
SECTION_ICON_PNG = 3
SECTION_SIGNATURE = 7

OFFICIAL_PUBKEY_HEX = (
    "5b6cbcfc102d421709f8374f8468d2da42a397f4d47f61bf5ec0d0803b571ffb"
)

VALID_CATEGORIES = {
    "Productivity",
    "Utilities",
    "Media",
    "System",
    "Developer",
    "Games",
    "Graphics",
    "Internet",
    "Apps",
}


def _normalize_argv(argv: Sequence[str]) -> List[str]:
    out: List[str] = []
    for arg in argv:
        mapped = PS_FLAG_ALIASES.get(arg.lower())
        out.append(mapped if mapped is not None else arg)
    return out


def utc_date() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%d")


def sanitize_pipe(text: Any) -> str:
    s = "" if text is None else str(text)
    return " ".join(s.replace("|", "/").replace("\r", " ").replace("\n", " ").split())


def sanitize_line(text: Any) -> str:
    s = "" if text is None else str(text)
    return " ".join(s.replace("\r", " ").replace("\n", " ").split())


def is_valid_handle(handle: str) -> bool:
    h = handle.strip()
    if len(h) < 3 or len(h) > 24:
        return False
    return all((c.isascii() and (c.islower() or c.isdigit() or c in "_-")) for c in h)


def is_valid_app_id(app_id: str) -> bool:
    a = app_id.strip()
    if len(a) < 3 or len(a) > 64 or ".." in a or "/" in a or "\\" in a:
        return False
    return all((c.isascii() and (c.isalnum() or c in "._-")) for c in a)


def is_valid_version(ver: str) -> bool:
    v = ver.strip()
    if not v or len(v) > 32 or ".." in v or "/" in v or "\\" in v:
        return False
    return all((c.isascii() and (c.isalnum() or c in "._-+")) for c in v)


def inspect_artapp_bytes(raw: bytes) -> Dict[str, Any]:
    """Validates an ``*.artapp`` binary container and extracts manifest, icon, SHA-256, and signature status."""
    if len(raw) < ARTAPP_HEADER_SIZE:
        raise ValueError("File is shorter than 32-byte .artapp header")
    if raw[0:8] != ARTAPP_MAGIC:
        raise ValueError("Invalid .artapp magic header (expected ARTAPP\\0\\x01)")

    version, _arch, section_count, total_size, payload_crc32, _flags = struct.unpack_from(
        "<HHIQII", raw, 8
    )
    if version != 1:
        raise ValueError(f"Unsupported .artapp container version: {version}")
    if total_size != len(raw):
        raise ValueError(
            f".artapp size mismatch (header={total_size}, actual={len(raw)})"
        )
    if section_count == 0 or section_count > 64:
        raise ValueError(f"Invalid .artapp section count: {section_count}")

    dir_end = ARTAPP_HEADER_SIZE + section_count * ARTAPP_SECTION_SIZE
    if dir_end > len(raw):
        raise ValueError(".artapp section directory truncated")

    calc_crc = zlib.crc32(memoryview(raw)[ARTAPP_HEADER_SIZE:]) & 0xFFFFFFFF
    if calc_crc != payload_crc32:
        raise ValueError(".artapp payload CRC32 integrity mismatch")

    manifest_raw = b""
    icon_png = b""
    sig_bytes = b""
    has_elf = False

    for idx in range(section_count):
        off_pos = ARTAPP_HEADER_SIZE + idx * ARTAPP_SECTION_SIZE
        kind, _sf, _res, offset, length, sec_crc, _pad = struct.unpack_from(
            "<HHIQQII", raw, off_pos
        )
        end = offset + length
        if offset < dir_end or end > len(raw):
            raise ValueError(f".artapp section #{idx} bounds out of range")
        sec_data = raw[offset:end]
        if (zlib.crc32(sec_data) & 0xFFFFFFFF) != sec_crc:
            raise ValueError(f".artapp section #{idx} CRC32 mismatch")
        if kind == SECTION_MANIFEST:
            manifest_raw = sec_data
        elif kind == SECTION_ELF64:
            has_elf = True
        elif kind == SECTION_ICON_PNG:
            icon_png = sec_data
        elif kind == SECTION_SIGNATURE:
            sig_bytes = sec_data

    if not manifest_raw:
        raise ValueError(".artapp missing required MANIFEST section")
    if not has_elf:
        raise ValueError(".artapp missing required ELF64 executable section")

    manifest: Dict[str, str] = {}
    for line in manifest_raw.decode("utf-8", errors="replace").splitlines():
        t = line.strip()
        if not t or t.startswith("#"):
            continue
        if "=" in t:
            k, v = t.split("=", 1)
            manifest[k.strip()] = v.strip()

    app_id = manifest.get("id", "").strip()
    if not is_valid_app_id(app_id):
        raise ValueError(f"Invalid manifest app id: {app_id!r}")

    app_version = manifest.get("version", "1.0.0").strip()
    if not is_valid_version(app_version):
        raise ValueError(f"Invalid manifest version: {app_version!r}")

    category = manifest.get("category", "Utilities").strip()
    if category not in VALID_CATEGORIES:
        category = "Utilities"

    sig_pubkey_hex = ""
    if len(sig_bytes) == 96:
        sig_pubkey_hex = sig_bytes[:32].hex()
        if sig_pubkey_hex == OFFICIAL_PUBKEY_HEX:
            sig_status = "Trusted (Official)"
        else:
            sig_status = "Signed (Developer)"
    elif sig_bytes:
        sig_status = "Invalid Signature"
    else:
        sig_status = "Unsigned"

    return {
        "app_id": app_id,
        "name": manifest.get("name", app_id).strip() or app_id,
        "version": app_version,
        "category": category,
        "summary": manifest.get("description", "").strip(),
        "description": manifest.get("help_details", "").strip()
        or manifest.get("description", "").strip(),
        "min_os_version": manifest.get("min_os_version", "1.0.0.2701").strip(),
        "permissions": manifest.get("permissions", "").strip(),
        "package_size": len(raw),
        "package_sha256": hashlib.sha256(raw).hexdigest(),
        "signature_status": sig_status,
        "sig_pubkey_hex": sig_pubkey_hex,
        "icon_png": icon_png,
    }


def load_registry(store_dir: Path) -> Tuple[List[Dict[str, Any]], List[Dict[str, Any]]]:
    dev_path = store_dir / "developers.json"
    app_path = store_dir / "apps.json"

    if not dev_path.is_file():
        raise FileNotFoundError(f"Missing developer registry: {dev_path}")
    if not app_path.is_file():
        raise FileNotFoundError(f"Missing app registry: {app_path}")

    dev_doc = json.loads(dev_path.read_text(encoding="utf-8"))
    app_doc = json.loads(app_path.read_text(encoding="utf-8"))

    devs = dev_doc.get("developers")
    apps = app_doc.get("apps")
    if not isinstance(devs, list):
        raise ValueError("store/developers.json must contain a 'developers' array")
    if not isinstance(apps, list):
        raise ValueError("store/apps.json must contain an 'apps' array")

    return devs, apps


def validate_registry(
    store_dir: Path, devs: List[Dict[str, Any]], apps: List[Dict[str, Any]]
) -> Dict[str, Dict[str, Any]]:
    dev_map: Dict[str, Dict[str, Any]] = {}
    for idx, d in enumerate(devs):
        if not isinstance(d, dict):
            raise ValueError(f"developers[{idx}] must be an object")
        handle = str(d.get("handle", "")).strip()
        if not is_valid_handle(handle):
            raise ValueError(f"developers[{idx}] has invalid handle: {handle!r}")
        if handle in dev_map:
            raise ValueError(f"Duplicate developer handle: {handle!r}")
        name = str(d.get("display_name", "")).strip()
        if not name:
            raise ValueError(f"Developer {handle!r} missing display_name")
        dev_map[handle] = d

    seen_apps: set[str] = set()
    for idx, a in enumerate(apps):
        if not isinstance(a, dict):
            raise ValueError(f"apps[{idx}] must be an object")
        app_id = str(a.get("app_id", "")).strip()
        if not is_valid_app_id(app_id):
            raise ValueError(f"apps[{idx}] has invalid app_id: {app_id!r}")
        if app_id in seen_apps:
            raise ValueError(f"Duplicate app_id: {app_id!r}")
        seen_apps.add(app_id)

        ver = str(a.get("version", "")).strip()
        if not is_valid_version(ver):
            raise ValueError(f"App {app_id!r} has invalid version: {ver!r}")

        dev_h = str(a.get("developer_handle", "")).strip()
        if dev_h not in dev_map:
            raise ValueError(
                f"App {app_id!r} references unknown developer_handle {dev_h!r}"
            )

        pkg_url = str(a.get("package_url", "")).strip()
        if not (pkg_url.startswith("https://") or pkg_url.startswith("http://")):
            raise ValueError(
                f"App {app_id!r} package_url must start with https:// or http:// (got {pkg_url!r})"
            )

        sha = str(a.get("package_sha256", "")).strip().lower()
        if len(sha) != 64 or any(c not in "0123456789abcdef" for c in sha):
            raise ValueError(f"App {app_id!r} has invalid 64-hex package_sha256: {sha!r}")

        pkg_size = int(a.get("package_size", 0))
        if pkg_size <= 0:
            raise ValueError(f"App {app_id!r} package_size must be > 0")

    # Validate optional OTA manifests if present
    updates_dir = store_dir / "updates"
    for ch in ("stable", "beta"):
        mpath = updates_dir / ch / "manifest.cfg"
        if mpath.is_file():
            text = mpath.read_text(encoding="utf-8")
            kv: Dict[str, str] = {}
            for line in text.splitlines():
                t = line.strip()
                if not t or t.startswith("#") or "=" not in t:
                    continue
                k, v = t.split("=", 1)
                kv[k.strip()] = v.strip()
            for req in ("version", "package_url", "package_sha256"):
                if not kv.get(req):
                    raise ValueError(f"{mpath} missing required field '{req}'")
            if len(kv["package_sha256"]) != 64:
                raise ValueError(f"{mpath} has invalid 64-hex package_sha256")

    return dev_map


def sync_apps_from_dir(
    store_dir: Path,
    apps_dir: Path,
    release_tag: str,
    repo: str,
    developer_handle: str,
) -> int:
    if not apps_dir.is_dir():
        raise FileNotFoundError(f"Apps directory not found: {apps_dir}")
    if not release_tag.strip():
        raise ValueError("--release-tag is required when using --sync-apps-dir")

    devs, existing_apps = load_registry(store_dir)
    dev_map = validate_registry(store_dir, devs, existing_apps)
    if developer_handle not in dev_map:
        raise ValueError(
            f"Developer handle {developer_handle!r} not found in {store_dir / 'developers.json'}"
        )

    by_id: Dict[str, Dict[str, Any]] = {
        str(a["app_id"]): a for a in existing_apps if isinstance(a, dict) and "app_id" in a
    }
    icons_dir = store_dir / "icons"
    icons_dir.mkdir(parents=True, exist_ok=True)
    today = utc_date()
    repo_clean = repo.strip().strip("/")
    tag_clean = release_tag.strip()

    synced = 0
    for artapp_file in sorted(apps_dir.glob("*.artapp")):
        if artapp_file.name.endswith("-setup.artapp"):
            continue
        meta = inspect_artapp_bytes(artapp_file.read_bytes())
        app_id = meta["app_id"]

        has_icon = False
        if meta["icon_png"]:
            (icons_dir / f"{app_id}.png").write_bytes(meta["icon_png"])
            has_icon = True
        elif (icons_dir / f"{app_id}.png").is_file():
            has_icon = True

        pkg_url = f"https://github.com/{repo_clean}/releases/download/{tag_clean}/{artapp_file.name}"
        prev = by_id.get(app_id, {})
        releases: List[Dict[str, Any]] = list(prev.get("releases", []))
        rel_entry = {
            "version": meta["version"],
            "size": meta["package_size"],
            "released_at": today,
            "changelog": prev.get("changelog") or f"Release v{meta['version']}",
        }
        releases = [r for r in releases if r.get("version") != meta["version"]]
        releases.insert(0, rel_entry)

        by_id[app_id] = {
            "app_id": app_id,
            "name": meta["name"],
            "version": meta["version"],
            "category": meta["category"],
            "developer_handle": prev.get("developer_handle", developer_handle),
            "summary": meta["summary"] or prev.get("summary", meta["name"]),
            "description": meta["description"] or prev.get("description", meta["summary"]),
            "changelog": rel_entry["changelog"],
            "min_os_version": meta["min_os_version"],
            "permissions": meta["permissions"],
            "website": prev.get("website", f"https://github.com/{repo_clean}"),
            "package_url": pkg_url,
            "package_size": meta["package_size"],
            "package_sha256": meta["package_sha256"],
            "signature_status": meta["signature_status"],
            "downloads": int(prev.get("downloads", 0)),
            "has_icon": has_icon,
            "published": bool(prev.get("published", True)),
            "updated_at": today,
            "releases": releases[:12],
        }
        synced += 1

    ordered = sorted(by_id.values(), key=lambda x: str(x["name"]).lower())
    (store_dir / "apps.json").write_text(
        json.dumps({"apps": ordered}, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    print(f"[GH-STORE] Synced {synced} .artapp package(s) into {store_dir / 'apps.json'} (tag={tag_clean})")
    return synced


def format_app_row_kv(app: Dict[str, Any], dev: Dict[str, Any]) -> str:
    # Exact column layout parsed by kernel/src/store.rs::parse_app_row:
    # APP|id|name|ver|cat|dev_h|dev_n|verif|dls|size|sig|summary|published
    return "|".join(
        [
            "APP",
            sanitize_pipe(app["app_id"]),
            sanitize_pipe(app["name"]),
            sanitize_pipe(app["version"]),
            sanitize_pipe(app.get("category", "Utilities")),
            sanitize_pipe(dev["handle"]),
            sanitize_pipe(dev["display_name"]),
            "1" if dev.get("verified") else "0",
            str(int(app.get("downloads", 0))),
            str(int(app.get("package_size", 0))),
            sanitize_pipe(app.get("signature_status", "Unsigned")),
            sanitize_pipe(app.get("summary", "")),
            "1" if app.get("published", True) else "0",
        ]
    )


def format_dev_row_kv(dev: Dict[str, Any], app_count: int, total_downloads: int) -> str:
    # Exact column layout parsed by kernel/src/store.rs::fetch_developers:
    # DEV|handle|display_name|verif|country|app_count|total_downloads|bio|website
    return "|".join(
        [
            "DEV",
            sanitize_pipe(dev["handle"]),
            sanitize_pipe(dev["display_name"]),
            "1" if dev.get("verified") else "0",
            sanitize_pipe(dev.get("country", "")),
            str(app_count),
            str(total_downloads),
            sanitize_pipe(dev.get("bio", "")),
            sanitize_pipe(dev.get("website", "")),
        ]
    )


def format_kv_map(fields: Sequence[Tuple[str, Any]]) -> str:
    return "\n".join(f"{k}={sanitize_line(v)}" for k, v in fields) + "\n"


def render_static_portal_html(repo: str) -> str:
    repo_clean = repo.strip().strip("/")
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Artan OS — Store &amp; OTA Updates</title>
  <style>
    :root {{
      --bg: #0b1220;
      --surface: rgba(20, 31, 52, 0.82);
      --border: rgba(148, 163, 184, 0.18);
      --text: #e2e8f0;
      --muted: #94a3b8;
      --accent: #38bdf8;
      --ok: #34d399;
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      background: radial-gradient(circle at top right, #172554 0%, var(--bg) 55%);
      color: var(--text);
      min-height: 100vh;
    }}
    .wrap {{ max-width: 1040px; margin: 0 auto; padding: 36px 20px 64px; }}
    header {{
      display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center;
      gap: 16px; margin-bottom: 28px;
    }}
    h1 {{ margin: 0; font-size: 28px; letter-spacing: -0.02em; }}
    .sub {{ color: var(--muted); margin: 6px 0 0; font-size: 14px; }}
    .pill {{
      display: inline-flex; align-items: center; gap: 8px;
      padding: 6px 12px; border-radius: 999px; font-size: 12px;
      background: rgba(56, 189, 248, 0.12); color: var(--accent);
      border: 1px solid rgba(56, 189, 248, 0.3); text-decoration: none;
    }}
    .card {{
      background: var(--surface); border: 1px solid var(--border);
      border-radius: 14px; padding: 18px 20px; margin-bottom: 16px;
      backdrop-filter: blur(12px);
    }}
    .grid {{
      display: grid; grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
      gap: 14px;
    }}
    .sec-title {{ font-size: 16px; margin: 26px 0 12px; color: #f8fafc; }}
    .meta {{ color: var(--muted); font-size: 13px; margin-top: 6px; }}
    .badge-ok {{ color: var(--ok); font-size: 12px; }}
    .btn {{
      display: inline-block; margin-top: 12px; padding: 8px 14px; border-radius: 8px;
      background: var(--accent); color: #061322; font-weight: 600;
      font-size: 13px; text-decoration: none;
    }}
    code {{
      background: rgba(15, 23, 42, 0.8); padding: 2px 6px; border-radius: 6px;
      font-size: 12px; color: #cbd5e1;
    }}
  </style>
</head>
<body>
  <div class="wrap">
    <header>
      <div>
        <h1>Artan OS Store &amp; OTA Repository</h1>
        <p class="sub">Static GitHub Pages &amp; GitHub Releases distribution for signed <code>.artapp</code> and <code>.artupd</code> packages.</p>
      </div>
      <a class="pill" href="https://github.com/{repo_clean}" target="_blank" rel="noreferrer">GitHub: {repo_clean}</a>
    </header>

    <div class="card" id="ota-card">
      <strong>System Updates (OTA)</strong>
      <div class="meta" id="ota-status">Checking published release channels...</div>
    </div>

    <h2 class="sec-title">Applications</h2>
    <div class="grid" id="apps-grid">
      <div class="card"><div class="meta">Loading catalog...</div></div>
    </div>

    <h2 class="sec-title">Developers</h2>
    <div class="grid" id="devs-grid">
      <div class="card"><div class="meta">Loading developers...</div></div>
    </div>
  </div>
  <script>
    const fmtBytes = (b) => b >= 1048576 ? (b / 1048576).toFixed(1) + ' MiB' : b >= 1024 ? Math.round(b / 1024) + ' KiB' : b + ' B';
    const esc = (s) => String(s || '').replace(/[&<>"']/g, (c) => ({{'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}}[c]));

    async function load() {{
      try {{
        const r = await fetch('./v1/updates/stable/release.json');
        if (r.ok) {{
          const u = await r.json();
          document.getElementById('ota-status').innerHTML =
            `Stable channel: <strong>v${{esc(u.version)}}</strong> (${{esc(u.released_at)}}) &middot; ${{fmtBytes(u.package_size)}} &middot; ${{esc(u.summary)}} ` +
            `<br><a class="btn" href="${{esc(u.package_url)}}">Download .artupd</a>`;
        }} else {{
          document.getElementById('ota-status').textContent = 'No OTA release published on the stable channel yet.';
        }}
      }} catch (_) {{
        document.getElementById('ota-status').textContent = 'No OTA release published on the stable channel yet.';
      }}

      try {{
        const r = await fetch('./v1/store/catalog.json');
        const data = r.ok ? await r.json() : {{ apps: [] }};
        const apps = data.apps || [];
        const grid = document.getElementById('apps-grid');
        if (!apps.length) {{
          grid.innerHTML = '<div class="card"><div class="meta">No applications published yet. Upload a <code>.artapp</code> release and update <code>store/apps.json</code>.</div></div>';
        }} else {{
          grid.innerHTML = apps.map((a) => `
            <div class="card">
              <strong>${{esc(a.name)}}</strong> <span class="meta">v${{esc(a.version)}}</span>
              <div class="meta">@${{esc(a.developer_handle)}} ${{a.developer_verified ? '&#10003;' : ''}} &middot; ${{esc(a.category)}} &middot; ${{fmtBytes(a.package_size)}}</div>
              <p class="meta">${{esc(a.summary)}}</p>
              <div class="badge-ok">${{esc(a.signature_status)}}</div>
              <a class="btn" href="${{esc(a.package_url)}}">Download .artapp</a>
            </div>`).join('');
        }}
      }} catch (_) {{}}

      try {{
        const r = await fetch('./v1/store/developers.json');
        const data = r.ok ? await r.json() : {{ developers: [] }};
        const devs = data.developers || [];
        const grid = document.getElementById('devs-grid');
        grid.innerHTML = devs.map((d) => `
          <div class="card">
            <strong>${{esc(d.display_name)}}</strong> ${{d.verified ? '<span class="badge-ok">&#10003;</span>' : ''}}
            <div class="meta">@${{esc(d.handle)}}${{d.country ? ' &middot; ' + esc(d.country) : ''}} &middot; ${{d.app_count}} app(s)</div>
            <p class="meta">${{esc(d.bio)}}</p>
          </div>`).join('') || '<div class="card"><div class="meta">No developers registered.</div></div>';
      }} catch (_) {{}}
    }}
    load();
  </script>
</body>
</html>
"""


def build_static_site(store_dir: Path, out_dir: Path, repo: str) -> None:
    devs, apps = load_registry(store_dir)
    dev_map = validate_registry(store_dir, devs, apps)

    if out_dir.exists():
        shutil.rmtree(out_dir)

    store_out = out_dir / "v1" / "store"
    apps_out = store_out / "apps"
    devs_out = store_out / "developers"
    icons_out = store_out / "icons"
    updates_out = out_dir / "v1" / "updates"

    for d in (apps_out, devs_out, icons_out, updates_out):
        d.mkdir(parents=True, exist_ok=True)

    # Required so GitHub Pages serves dotfiles/paths verbatim without Jekyll processing.
    (out_dir / ".nojekyll").write_text("", encoding="utf-8")
    (out_dir / "index.html").write_text(
        render_static_portal_html(repo), encoding="utf-8", newline="\n"
    )

    published_apps = [a for a in apps if a.get("published", True)]
    published_apps.sort(key=lambda x: str(x["name"]).lower())

    # Copy icons
    src_icons = store_dir / "icons"
    if src_icons.is_dir():
        for png in src_icons.glob("*.png"):
            shutil.copy2(png, icons_out / png.name)

    # Build catalog & per-app detail files
    catalog_kv_lines: List[str] = []
    catalog_json_items: List[Dict[str, Any]] = []
    apps_by_dev: Dict[str, List[Dict[str, Any]]] = {h: [] for h in dev_map}

    for app in published_apps:
        dev = dev_map[app["developer_handle"]]
        apps_by_dev[dev["handle"]].append(app)
        catalog_kv_lines.append(format_app_row_kv(app, dev))

        has_icon = bool(app.get("has_icon")) or (icons_out / f"{app['app_id']}.png").is_file()
        enriched = {
            "app_id": app["app_id"],
            "name": app["name"],
            "version": app["version"],
            "category": app.get("category", "Utilities"),
            "summary": app.get("summary", ""),
            "description": app.get("description", app.get("summary", "")),
            "changelog": app.get("changelog", ""),
            "min_os_version": app.get("min_os_version", "1.0.0.2701"),
            "permissions": app.get("permissions", ""),
            "website": app.get("website", ""),
            "developer_handle": dev["handle"],
            "developer_name": dev["display_name"],
            "developer_verified": bool(dev.get("verified", False)),
            "package_url": app["package_url"],
            "package_size": int(app["package_size"]),
            "package_sha256": str(app["package_sha256"]).lower(),
            "signature_status": app.get("signature_status", "Unsigned"),
            "downloads": int(app.get("downloads", 0)),
            "has_icon": has_icon,
            "updated_at": app.get("updated_at", utc_date()),
            "releases": app.get("releases", []),
        }
        catalog_json_items.append(enriched)

        detail_lines = format_kv_map(
            [
                ("app_id", enriched["app_id"]),
                ("name", enriched["name"]),
                ("version", enriched["version"]),
                ("category", enriched["category"]),
                ("summary", enriched["summary"]),
                ("description", enriched["description"]),
                ("changelog", enriched["changelog"]),
                ("min_os_version", enriched["min_os_version"]),
                ("permissions", enriched["permissions"]),
                ("website", enriched["website"]),
                ("developer_handle", enriched["developer_handle"]),
                ("developer_name", enriched["developer_name"]),
                ("developer_verified", "1" if enriched["developer_verified"] else "0"),
                ("package_url", enriched["package_url"]),
                ("package_size", enriched["package_size"]),
                ("package_sha256", enriched["package_sha256"]),
                ("signature_status", enriched["signature_status"]),
                ("downloads", enriched["downloads"]),
                ("has_icon", "1" if enriched["has_icon"] else "0"),
                ("updated_at", enriched["updated_at"]),
            ]
        )
        rel_rows: List[str] = []
        for rel in enriched["releases"]:
            rel_rows.append(
                "|".join(
                    [
                        "RELEASE",
                        sanitize_pipe(rel.get("version", enriched["version"])),
                        str(int(rel.get("size", enriched["package_size"]))),
                        sanitize_pipe(rel.get("released_at", enriched["updated_at"])),
                        sanitize_pipe(rel.get("changelog", "")),
                    ]
                )
            )
        if rel_rows:
            detail_lines += "\n".join(rel_rows) + "\n"

        safe_id = quote(enriched["app_id"], safe="._-")
        (apps_out / f"{safe_id}.kv").write_text(detail_lines, encoding="utf-8", newline="\n")
        (apps_out / f"{safe_id}.json").write_text(
            json.dumps(enriched, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
            newline="\n",
        )

    (store_out / "catalog.kv").write_text(
        ("\n".join(catalog_kv_lines) + "\n") if catalog_kv_lines else "",
        encoding="utf-8",
        newline="\n",
    )
    (store_out / "catalog.json").write_text(
        json.dumps({"apps": catalog_json_items}, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )

    # Build developers directory & individual Developer Profile Pages
    dev_kv_lines: List[str] = []
    dev_json_items: List[Dict[str, Any]] = []

    for dev in devs:
        handle = dev["handle"]
        owned = apps_by_dev.get(handle, [])
        app_count = len(owned)
        total_dls = sum(int(a.get("downloads", 0)) for a in owned)
        dev_kv_lines.append(format_dev_row_kv(dev, app_count, total_dls))

        dev_record = {
            "handle": handle,
            "display_name": dev["display_name"],
            "verified": bool(dev.get("verified", False)),
            "bio": dev.get("bio", ""),
            "website": dev.get("website", ""),
            "country": dev.get("country", ""),
            "ed25519_pubkey": dev.get("ed25519_pubkey", ""),
            "created_at": dev.get("created_at", ""),
            "app_count": app_count,
            "total_downloads": total_dls,
        }
        dev_json_items.append(dev_record)

        page_kv = format_kv_map(
            [
                ("handle", dev_record["handle"]),
                ("display_name", dev_record["display_name"]),
                ("verified", "1" if dev_record["verified"] else "0"),
                ("bio", dev_record["bio"]),
                ("website", dev_record["website"]),
                ("country", dev_record["country"]),
                ("ed25519_pubkey", dev_record["ed25519_pubkey"]),
                ("created_at", dev_record["created_at"]),
                ("app_count", dev_record["app_count"]),
                ("total_downloads", dev_record["total_downloads"]),
            ]
        )
        if owned:
            page_kv += "\n".join(format_app_row_kv(a, dev) for a in owned) + "\n"

        safe_h = quote(handle, safe="_-")
        (devs_out / f"{safe_h}.kv").write_text(page_kv, encoding="utf-8", newline="\n")
        (devs_out / f"{safe_h}.json").write_text(
            json.dumps({**dev_record, "apps": owned}, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
            newline="\n",
        )

    (store_out / "developers.kv").write_text(
        ("\n".join(dev_kv_lines) + "\n") if dev_kv_lines else "",
        encoding="utf-8",
        newline="\n",
    )
    (store_out / "developers.json").write_text(
        json.dumps({"developers": dev_json_items}, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )

    # Copy signed OTA manifests & release.json (never copy large .artupd binaries to Pages)
    src_updates = store_dir / "updates"
    copied_channels: List[str] = []
    for ch in ("stable", "beta"):
        ch_src = src_updates / ch
        ch_dst = updates_out / ch
        manifest = ch_src / "manifest.cfg"
        rel_json = ch_src / "release.json"
        if manifest.is_file() or rel_json.is_file():
            ch_dst.mkdir(parents=True, exist_ok=True)
            if manifest.is_file():
                shutil.copy2(manifest, ch_dst / "manifest.cfg")
            if rel_json.is_file():
                shutil.copy2(rel_json, ch_dst / "release.json")
            copied_channels.append(ch)

    print(
        f"[GH-STORE] Built static site in {out_dir}: "
        f"{len(published_apps)} app(s), {len(devs)} developer(s), "
        f"OTA channels={copied_channels or ['none']}"
    )


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        prog="build-github-repo.py",
        description="Build and validate the static GitHub Pages Artan OS Store & OTA repository.",
    )
    parser.add_argument(
        "--store-dir",
        default=str(REPO_ROOT / "store"),
        help="Input store registry directory (default: store).",
    )
    parser.add_argument(
        "--out-dir",
        default=str(REPO_ROOT / "dist" / "gh-pages"),
        help="Output static site directory (default: dist/gh-pages).",
    )
    parser.add_argument(
        "--repo",
        default="onurkolofficial/Artan-OS",
        help="GitHub owner/repo slug (default: onurkolofficial/Artan-OS).",
    )
    parser.add_argument(
        "--sync-apps-dir",
        default="",
        help="Optional directory of built *.artapp packages (e.g. build/apps) to sync into store/apps.json.",
    )
    parser.add_argument(
        "--release-tag",
        default="",
        help="GitHub Release tag for package_url when --sync-apps-dir is used (e.g. store-v1).",
    )
    parser.add_argument(
        "--developer",
        default="artan",
        help="Default developer handle assigned to newly synced apps (default: artan).",
    )
    parser.add_argument(
        "--validate-only",
        action="store_true",
        help="Validate store/developers.json, store/apps.json, and OTA manifests without emitting files.",
    )
    args = parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))

    store_dir = Path(args.store_dir)
    if not store_dir.is_absolute():
        store_dir = (REPO_ROOT / store_dir).resolve()

    try:
        if args.sync_apps_dir.strip():
            apps_dir = Path(args.sync_apps_dir.strip())
            if not apps_dir.is_absolute():
                apps_dir = (REPO_ROOT / apps_dir).resolve()
            sync_apps_from_dir(
                store_dir=store_dir,
                apps_dir=apps_dir,
                release_tag=args.release_tag,
                repo=args.repo,
                developer_handle=args.developer,
            )

        devs, apps = load_registry(store_dir)
        validate_registry(store_dir, devs, apps)
        if args.validate_only:
            print(
                f"[GH-STORE] Validation OK ({len(devs)} developer(s), {len(apps)} app(s))."
            )
            return 0

        out_dir = Path(args.out_dir)
        if not out_dir.is_absolute():
            out_dir = (REPO_ROOT / out_dir).resolve()
        build_static_site(store_dir, out_dir, args.repo)
    except Exception as exc:
        print(f"[GH-STORE] ERROR: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
