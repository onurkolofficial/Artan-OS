#!/usr/bin/env python3
"""Artan OS Cloud Service — Zero-Dependency OTA Updates, Application Store & Developer Portal.

Designed for Google Cloud Run (stateless/containerized server on ``0.0.0.0:$PORT``)
and local QEMU SLIRP testing (reachable from Artan OS guest at ``http://10.0.2.2:<PORT>``).

Endpoints:
  GET  /healthz
  GET  /store, /developer                            (Web Store & Developer Console)
  GET  /v1/updates/manifest?channel=...&version=...
  GET  /v1/updates/check?channel=...&version=...
  GET  /v1/updates/packages/<channel>/<filename>
  GET  /v1/store/catalog?q=&category=&developer=&format=kv|json
  GET  /v1/store/apps/<app_id>?format=kv|json
  GET  /v1/store/developers?format=kv|json
  GET  /v1/store/developers/<handle>?format=kv|json
  GET  /v1/store/packages/<app_id>/<filename>
  GET  /v1/store/icons/<app_id>.png
  POST /v1/dev/register                              (Developer sign-up)
  POST /v1/dev/login                                 (Developer sign-in -> Bearer token)
  POST /v1/dev/logout                                (Revoke Bearer token)
  GET  /v1/dev/me?format=kv|json                     (Authenticated developer profile)
  POST /v1/dev/profile                               (Update developer profile)
  GET  /v1/dev/apps?format=kv|json                   (Developer's own apps)
  POST /v1/dev/apps/publish                          (Upload & publish .artapp binary)
  POST /v1/dev/apps/<app_id>/update                  (Update metadata / publish state)
  POST /v1/dev/apps/<app_id>/unpublish               (Unpublish app)
  DELETE /v1/dev/apps/<app_id>                       (Delete owned app)
"""

from __future__ import annotations

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs, unquote, urlparse

from store_db import StoreDatabase, sanitize_line, sanitize_pipe

SERVICE_DIR = Path(__file__).resolve().parent
RELEASES_DIR = Path(os.environ.get("RELEASES_DIR", str(SERVICE_DIR / "releases"))).resolve()
DATA_DIR = Path(os.environ.get("DATA_DIR", str(SERVICE_DIR / "data"))).resolve()
DB_PATH_ENV = os.environ.get("DB_PATH", "").strip()
CDN_BASE_URL = os.environ.get("CDN_BASE_URL", "").strip().rstrip("/")
VALID_CHANNELS = {"stable", "beta"}
STREAM_CHUNK_BYTES = 64 * 1024
MAX_UPLOAD_BYTES = 16 * 1024 * 1024

STORE_DB = StoreDatabase(DATA_DIR, Path(DB_PATH_ENV) if DB_PATH_ENV else None)


def _parse_version_tuple(ver: str) -> tuple[int, ...]:
    clean = ver.strip().lstrip("vV")
    parts = []
    for seg in clean.split("."):
        num = seg.split("-", 1)[0].split("+", 1)[0].strip()
        try:
            parts.append(int(num))
        except ValueError:
            parts.append(0)
    return tuple(parts or [0])


def _version_gt(a: str, b: str) -> bool:
    va = _parse_version_tuple(a)
    vb = _parse_version_tuple(b)
    n = max(len(va), len(vb))
    va = va + (0,) * (n - len(va))
    vb = vb + (0,) * (n - len(vb))
    return va > vb


def _safe_filename(name: str) -> bool:
    if not name or "/" in name or "\\" in name or ".." in name or "\x00" in name:
        return False
    return all(c.isalnum() or c in "._-" for c in name)


def _format_app_row_kv(a: dict[str, Any], include_published: bool = False) -> str:
    cols = [
        "APP",
        sanitize_pipe(a["app_id"]),
        sanitize_pipe(a["name"]),
        sanitize_pipe(a["version"]),
        sanitize_pipe(a["category"]),
        sanitize_pipe(a["developer_handle"]),
        sanitize_pipe(a["developer_name"]),
        "1" if a["developer_verified"] else "0",
        str(a["downloads"]),
        str(a["package_size"]),
        sanitize_pipe(a["signature_status"]),
        sanitize_pipe(a["summary"]),
    ]
    if include_published:
        cols.append("1" if a.get("published", True) else "0")
    return "|".join(cols)


def _format_dev_row_kv(d: dict[str, Any]) -> str:
    return "|".join(
        [
            "DEV",
            sanitize_pipe(d["handle"]),
            sanitize_pipe(d["display_name"]),
            "1" if d["verified"] else "0",
            sanitize_pipe(d.get("country", "")),
            str(d.get("app_count", 0)),
            str(d.get("total_downloads", 0)),
            sanitize_pipe(d.get("bio", "")),
            sanitize_pipe(d.get("website", "")),
        ]
    )


def _format_kv_map(fields: list[tuple[str, Any]]) -> str:
    return "\n".join(f"{k}={sanitize_line(str(v))}" for k, v in fields) + "\n"


def _parse_kv_or_json(raw: bytes) -> dict[str, str]:
    text = raw.decode("utf-8", errors="replace").strip()
    if not text:
        return {}
    if text.startswith("{"):
        obj = json.loads(text)
        if isinstance(obj, dict):
            return {str(k): ("" if v is None else str(v)) for k, v in obj.items()}
        return {}
    out: dict[str, str] = {}
    for line in text.splitlines():
        t = line.strip()
        if not t or t.startswith("#"):
            continue
        if "=" in t:
            k, v = t.split("=", 1)
            out[k.strip()] = v.strip()
    return out


class ArtanCloudHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "ArtanCloud/1.0"

    def log_message(self, fmt: str, *args) -> None:
        print(f"[artan-cloud] {self.address_string()} - {fmt % args}", flush=True)

    def _send_bytes(
        self,
        status: int,
        body: bytes,
        content_type: str,
        extra_headers: dict[str, str] | None = None,
    ) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        if extra_headers:
            for k, v in extra_headers.items():
                self.send_header(k, v)
        self.end_headers()
        if body:
            self.wfile.write(body)

    def _send_json(self, status: int, obj: dict[str, Any]) -> None:
        raw = (json.dumps(obj, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        self._send_bytes(status, raw, "application/json; charset=utf-8")

    def _send_error_payload(self, status: int, msg: str, want_kv: bool) -> None:
        if want_kv:
            self._send_bytes(status, f"error={sanitize_line(msg)}\n".encode("utf-8"), "text/plain; charset=utf-8")
        else:
            self._send_json(status, {"error": msg})

    def _read_body(self, max_len: int = MAX_UPLOAD_BYTES) -> bytes:
        cl_str = self.headers.get("Content-Length", "0").strip()
        try:
            cl = int(cl_str)
        except ValueError:
            raise ValueError("Invalid Content-Length")
        if cl < 0 or cl > max_len:
            raise ValueError(f"Request body exceeds limit ({max_len} bytes)")
        if cl == 0:
            return b""
        buf = bytearray()
        while len(buf) < cl:
            chunk = self.rfile.read(min(STREAM_CHUNK_BYTES, cl - len(buf)))
            if not chunk:
                break
            buf.extend(chunk)
        if len(buf) != cl:
            raise ValueError("Truncated request body")
        return bytes(buf)

    def _bearer_token(self) -> str:
        auth = self.headers.get("Authorization", "").strip()
        if auth.lower().startswith("bearer "):
            return auth[7:].strip()
        return ""

    def _stream_file(self, pkg_path: Path, content_type: str = "application/octet-stream") -> None:
        file_size = pkg_path.stat().st_size
        start = 0
        end = file_size - 1
        status = 200
        range_hdr = self.headers.get("Range", "").strip()
        if range_hdr.startswith("bytes=") and file_size > 0:
            spec = range_hdr[6:].split(",", 1)[0].strip()
            if "-" in spec:
                s_str, e_str = spec.split("-", 1)
                try:
                    if s_str:
                        start = int(s_str)
                        end = int(e_str) if e_str else file_size - 1
                    else:
                        suffix = int(e_str)
                        start = max(0, file_size - suffix)
                        end = file_size - 1
                    if start < 0 or end >= file_size or start > end:
                        self._send_bytes(
                            416,
                            b"Range Not Satisfiable\n",
                            "text/plain; charset=utf-8",
                            {"Content-Range": f"bytes */{file_size}"},
                        )
                        return
                    status = 206
                except ValueError:
                    start, end, status = 0, file_size - 1, 200

        length = (end - start + 1) if file_size > 0 else 0
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{file_size}")
        self.send_header("Connection", "close")
        self.end_headers()

        if length > 0:
            with pkg_path.open("rb") as f:
                f.seek(start)
                rem = length
                while rem > 0:
                    chunk = f.read(min(STREAM_CHUNK_BYTES, rem))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    rem -= len(chunk)

    def do_GET(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        path = parsed.path.rstrip("/") or "/"
        qs = parse_qs(parsed.query)
        want_kv = (qs.get("format", [""])[0] or "").strip().lower() == "kv"

        if path == "/" or path == "/healthz":
            self._send_json(
                200,
                {
                    "status": "ok",
                    "service": "artan-cloud",
                    "endpoints": [
                        "/store",
                        "/developer",
                        "/v1/updates/manifest",
                        "/v1/updates/check",
                        "/v1/updates/packages/<channel>/<filename>",
                        "/v1/store/catalog",
                        "/v1/store/apps/<app_id>",
                        "/v1/store/developers",
                        "/v1/store/developers/<handle>",
                        "/v1/dev/register",
                        "/v1/dev/login",
                        "/v1/dev/me",
                        "/v1/dev/apps/publish",
                    ],
                },
            )
            return

        if path in ("/store", "/developer"):
            portal = SERVICE_DIR / "portal.html"
            if portal.is_file():
                self._send_bytes(200, portal.read_bytes(), "text/html; charset=utf-8")
            else:
                self._send_bytes(404, b"Portal not found\n", "text/plain; charset=utf-8")
            return

        # ── System OTA Update Endpoints ────────────────────────────────────────
        if path == "/v1/updates/manifest":
            channel = (qs.get("channel", ["stable"])[0] or "stable").strip().lower()
            if channel not in VALID_CHANNELS:
                self._send_bytes(400, b"Invalid channel\n", "text/plain; charset=utf-8")
                return
            manifest_path = RELEASES_DIR / channel / "manifest.cfg"
            if not manifest_path.is_file():
                self._send_bytes(404, b"No release published for channel\n", "text/plain; charset=utf-8")
                return
            self._send_bytes(200, manifest_path.read_bytes(), "text/plain; charset=utf-8")
            return

        if path == "/v1/updates/check":
            channel = (qs.get("channel", ["stable"])[0] or "stable").strip().lower()
            cur_ver = (qs.get("version", ["0.0.0.0"])[0] or "0.0.0.0").strip()
            if channel not in VALID_CHANNELS:
                self._send_json(400, {"error": "Invalid channel"})
                return
            meta_path = RELEASES_DIR / channel / "release.json"
            if not meta_path.is_file():
                self._send_json(404, {"error": "No release published for channel"})
                return
            meta = json.loads(meta_path.read_text(encoding="utf-8"))
            latest = str(meta.get("version", ""))
            self._send_json(
                200,
                {
                    "channel": channel,
                    "current_version": cur_ver,
                    "latest_version": latest,
                    "update_available": _version_gt(latest, cur_ver),
                    "release": meta,
                },
            )
            return

        if path.startswith("/v1/updates/packages/"):
            rest = path[len("/v1/updates/packages/") :]
            parts = rest.split("/")
            if len(parts) != 2:
                self._send_bytes(400, b"Expected /v1/updates/packages/<channel>/<filename>\n", "text/plain; charset=utf-8")
                return
            channel, filename = parts[0].strip().lower(), parts[1].strip()
            if channel not in VALID_CHANNELS or not _safe_filename(filename):
                self._send_bytes(400, b"Invalid package path\n", "text/plain; charset=utf-8")
                return
            if CDN_BASE_URL:
                self.send_response(302)
                self.send_header("Location", f"{CDN_BASE_URL}/{channel}/{filename}")
                self.send_header("Content-Length", "0")
                self.send_header("Connection", "close")
                self.end_headers()
                return
            pkg_path = (RELEASES_DIR / channel / filename).resolve()
            try:
                pkg_path.relative_to(RELEASES_DIR)
            except ValueError:
                self._send_bytes(403, b"Forbidden\n", "text/plain; charset=utf-8")
                return
            if not pkg_path.is_file():
                self._send_bytes(404, b"Package not found\n", "text/plain; charset=utf-8")
                return
            self._stream_file(pkg_path)
            return

        # ── Public Store Catalog, Apps & Developer Pages ───────────────────────
        if path == "/v1/store/catalog":
            q = (qs.get("q", [""])[0] or "").strip()
            cat = (qs.get("category", [""])[0] or "").strip()
            dev = (qs.get("developer", [""])[0] or "").strip()
            apps = STORE_DB.list_catalog(query=q, category=cat, developer=dev)
            if want_kv:
                text = "\n".join(_format_app_row_kv(a) for a in apps)
                if text:
                    text += "\n"
                self._send_bytes(200, text.encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, {"count": len(apps), "apps": apps})
            return

        if path.startswith("/v1/store/apps/"):
            app_id = unquote(path[len("/v1/store/apps/") :]).strip()
            detail = STORE_DB.get_app_detail(app_id)
            if not detail:
                self._send_error_payload(404, "Application not found", want_kv)
                return
            if want_kv:
                lines = [
                    f"app_id={sanitize_line(detail['app_id'])}",
                    f"name={sanitize_line(detail['name'])}",
                    f"version={sanitize_line(detail['version'])}",
                    f"category={sanitize_line(detail['category'])}",
                    f"summary={sanitize_line(detail['summary'])}",
                    f"description={sanitize_line(detail['description'])}",
                    f"changelog={sanitize_line(detail['changelog'])}",
                    f"min_os_version={sanitize_line(detail['min_os_version'])}",
                    f"permissions={sanitize_line(detail['permissions'])}",
                    f"website={sanitize_line(detail['website'])}",
                    f"developer_handle={sanitize_line(detail['developer_handle'])}",
                    f"developer_name={sanitize_line(detail['developer_name'])}",
                    f"developer_verified={'1' if detail['developer_verified'] else '0'}",
                    f"package_url={sanitize_line(detail['package_url'])}",
                    f"package_size={detail['package_size']}",
                    f"package_sha256={sanitize_line(detail['package_sha256'])}",
                    f"signature_status={sanitize_line(detail['signature_status'])}",
                    f"downloads={detail['downloads']}",
                    f"has_icon={'1' if detail['has_icon'] else '0'}",
                    f"updated_at={sanitize_line(detail['updated_at'])}",
                ]
                for rel in detail.get("releases", []):
                    lines.append(
                        "|".join(
                            [
                                "RELEASE",
                                sanitize_pipe(rel["version"]),
                                str(rel["package_size"]),
                                sanitize_pipe(rel["released_at"]),
                                sanitize_pipe(rel["changelog"]),
                            ]
                        )
                    )
                self._send_bytes(200, ("\n".join(lines) + "\n").encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, detail)
            return

        if path == "/v1/store/developers":
            devs = STORE_DB.list_developers()
            if want_kv:
                text = "\n".join(_format_dev_row_kv(d) for d in devs)
                if text:
                    text += "\n"
                self._send_bytes(200, text.encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, {"count": len(devs), "developers": devs})
            return

        if path.startswith("/v1/store/developers/"):
            handle = unquote(path[len("/v1/store/developers/") :]).strip()
            page = STORE_DB.get_developer_page(handle)
            if not page:
                self._send_error_payload(404, "Developer not found", want_kv)
                return
            if want_kv:
                lines = [
                    f"handle={sanitize_line(page['handle'])}",
                    f"display_name={sanitize_line(page['display_name'])}",
                    f"verified={'1' if page['verified'] else '0'}",
                    f"bio={sanitize_line(page['bio'])}",
                    f"website={sanitize_line(page['website'])}",
                    f"country={sanitize_line(page['country'])}",
                    f"ed25519_pubkey={sanitize_line(page['ed25519_pubkey'])}",
                    f"created_at={sanitize_line(page['created_at'])}",
                    f"app_count={page['app_count']}",
                    f"total_downloads={page['total_downloads']}",
                ]
                for a in page.get("apps", []):
                    lines.append(_format_app_row_kv(a))
                self._send_bytes(200, ("\n".join(lines) + "\n").encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, page)
            return

        if path.startswith("/v1/store/packages/"):
            rest = path[len("/v1/store/packages/") :]
            parts = rest.split("/")
            if len(parts) != 2:
                self._send_bytes(400, b"Invalid store package path\n", "text/plain; charset=utf-8")
                return
            app_id, filename = unquote(parts[0]).strip(), unquote(parts[1]).strip()
            pkg_path = STORE_DB.resolve_package_path(app_id, filename)
            if not pkg_path:
                self._send_bytes(404, b"Store package not found\n", "text/plain; charset=utf-8")
                return
            STORE_DB.increment_downloads(app_id)
            if CDN_BASE_URL:
                self.send_response(302)
                self.send_header("Location", f"{CDN_BASE_URL}/store/{app_id}/{filename}")
                self.send_header("Content-Length", "0")
                self.send_header("Connection", "close")
                self.end_headers()
                return
            self._stream_file(pkg_path)
            return

        if path.startswith("/v1/store/icons/") and path.endswith(".png"):
            app_id = unquote(path[len("/v1/store/icons/") : -4]).strip()
            icon_path = STORE_DB.resolve_icon_path(app_id)
            if not icon_path:
                self._send_bytes(404, b"Icon not found\n", "text/plain; charset=utf-8")
                return
            self._stream_file(icon_path, "image/png")
            return

        # ── Authenticated Developer Console GET Endpoints ──────────────────────
        if path == "/v1/dev/me":
            dev = STORE_DB.authenticate_token(self._bearer_token())
            if not dev:
                self._send_error_payload(401, "Developer authentication required", want_kv)
                return
            if want_kv:
                kv = _format_kv_map(
                    [
                        ("handle", dev["handle"]),
                        ("display_name", dev["display_name"]),
                        ("email", dev["email"]),
                        ("verified", "1" if dev["verified"] else "0"),
                        ("bio", dev["bio"]),
                        ("website", dev["website"]),
                        ("country", dev["country"]),
                        ("ed25519_pubkey", dev["ed25519_pubkey"]),
                        ("created_at", dev["created_at"]),
                        ("app_count", dev["app_count"]),
                        ("total_downloads", dev["total_downloads"]),
                    ]
                )
                self._send_bytes(200, kv.encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, dev)
            return

        if path == "/v1/dev/apps":
            dev = STORE_DB.authenticate_token(self._bearer_token())
            if not dev:
                self._send_error_payload(401, "Developer authentication required", want_kv)
                return
            apps = STORE_DB.list_dev_apps(dev["id"])
            if want_kv:
                text = "\n".join(_format_app_row_kv(a, include_published=True) for a in apps)
                if text:
                    text += "\n"
                self._send_bytes(200, text.encode("utf-8"), "text/plain; charset=utf-8")
            else:
                self._send_json(200, {"count": len(apps), "apps": apps})
            return

        self._send_error_payload(404, f"Not found: {path}", want_kv)

    def do_POST(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        path = parsed.path.rstrip("/") or "/"
        qs = parse_qs(parsed.query)
        want_kv = (qs.get("format", [""])[0] or "").strip().lower() == "kv"

        try:
            if path == "/v1/dev/register":
                fields = _parse_kv_or_json(self._read_body(64 * 1024))
                dev = STORE_DB.register_developer(
                    handle=fields.get("handle", ""),
                    display_name=fields.get("display_name", ""),
                    email=fields.get("email", ""),
                    password=fields.get("password", ""),
                    bio=fields.get("bio", ""),
                    website=fields.get("website", ""),
                    country=fields.get("country", ""),
                    ed25519_pubkey=fields.get("ed25519_pubkey", ""),
                )
                if want_kv:
                    kv = _format_kv_map(
                        [
                            ("token", dev["token"]),
                            ("handle", dev["handle"]),
                            ("display_name", dev["display_name"]),
                            ("email", dev["email"]),
                            ("verified", "1" if dev["verified"] else "0"),
                        ]
                    )
                    self._send_bytes(201, kv.encode("utf-8"), "text/plain; charset=utf-8")
                else:
                    self._send_json(201, dev)
                return

            if path == "/v1/dev/login":
                fields = _parse_kv_or_json(self._read_body(64 * 1024))
                dev = STORE_DB.login_developer(
                    fields.get("identifier", ""),
                    fields.get("password", ""),
                )
                if want_kv:
                    kv = _format_kv_map(
                        [
                            ("token", dev["token"]),
                            ("handle", dev["handle"]),
                            ("display_name", dev["display_name"]),
                            ("email", dev["email"]),
                            ("verified", "1" if dev["verified"] else "0"),
                        ]
                    )
                    self._send_bytes(200, kv.encode("utf-8"), "text/plain; charset=utf-8")
                else:
                    self._send_json(200, dev)
                return

            if path == "/v1/dev/logout":
                tok = self._bearer_token()
                if tok:
                    STORE_DB.logout_token(tok)
                if want_kv:
                    self._send_bytes(200, b"ok=true\n", "text/plain; charset=utf-8")
                else:
                    self._send_json(200, {"ok": True})
                return

            if path == "/v1/dev/profile":
                dev = STORE_DB.authenticate_token(self._bearer_token())
                if not dev:
                    self._send_error_payload(401, "Developer authentication required", want_kv)
                    return
                fields = _parse_kv_or_json(self._read_body(64 * 1024))
                updated = STORE_DB.update_developer_profile(
                    dev["id"],
                    display_name=fields.get("display_name"),
                    bio=fields.get("bio"),
                    website=fields.get("website"),
                    country=fields.get("country"),
                    ed25519_pubkey=fields.get("ed25519_pubkey"),
                )
                if want_kv:
                    kv = _format_kv_map(
                        [
                            ("handle", updated["handle"]),
                            ("display_name", updated["display_name"]),
                            ("bio", updated["bio"]),
                            ("website", updated["website"]),
                            ("country", updated["country"]),
                            ("verified", "1" if updated["verified"] else "0"),
                            ("ed25519_pubkey", updated["ed25519_pubkey"]),
                        ]
                    )
                    self._send_bytes(200, kv.encode("utf-8"), "text/plain; charset=utf-8")
                else:
                    self._send_json(200, updated)
                return

            if path == "/v1/dev/apps/publish":
                dev = STORE_DB.authenticate_token(self._bearer_token())
                if not dev:
                    self._send_error_payload(401, "Developer authentication required", want_kv)
                    return
                raw = self._read_body(MAX_UPLOAD_BYTES)
                if not raw:
                    self._send_error_payload(400, "Empty .artapp upload body", want_kv)
                    return
                hdr_dec = lambda name: unquote(self.headers.get(name, "").strip())
                app = STORE_DB.publish_app(
                    dev["id"],
                    raw,
                    summary_override=hdr_dec("X-Artan-Summary"),
                    description_override=hdr_dec("X-Artan-Description"),
                    category_override=hdr_dec("X-Artan-Category"),
                    changelog=hdr_dec("X-Artan-Changelog"),
                    website=hdr_dec("X-Artan-Website"),
                )
                if want_kv:
                    kv = _format_kv_map(
                        [
                            ("app_id", app["app_id"]),
                            ("name", app["name"]),
                            ("version", app["version"]),
                            ("category", app["category"]),
                            ("package_size", app["package_size"]),
                            ("signature_status", app["signature_status"]),
                        ]
                    )
                    self._send_bytes(201, kv.encode("utf-8"), "text/plain; charset=utf-8")
                else:
                    self._send_json(201, app)
                return

            if path.startswith("/v1/dev/apps/") and path.endswith("/update"):
                dev = STORE_DB.authenticate_token(self._bearer_token())
                if not dev:
                    self._send_error_payload(401, "Developer authentication required", want_kv)
                    return
                app_id = unquote(path[len("/v1/dev/apps/") : -len("/update")]).strip()
                fields = _parse_kv_or_json(self._read_body(64 * 1024))
                pub_val = None
                if "published" in fields:
                    pub_val = fields["published"].strip().lower() in ("1", "true", "yes", "on")
                app = STORE_DB.update_app_meta(
                    dev["id"],
                    app_id,
                    summary=fields.get("summary"),
                    description=fields.get("description"),
                    category=fields.get("category"),
                    changelog=fields.get("changelog"),
                    website=fields.get("website"),
                    published=pub_val,
                )
                if want_kv:
                    kv = _format_kv_map([("app_id", app["app_id"]), ("published", "1" if app["published"] else "0")])
                    self._send_bytes(200, kv.encode("utf-8"), "text/plain; charset=utf-8")
                else:
                    self._send_json(200, app)
                return

            if path.startswith("/v1/dev/apps/") and path.endswith("/unpublish"):
                dev = STORE_DB.authenticate_token(self._bearer_token())
                if not dev:
                    self._send_error_payload(401, "Developer authentication required", want_kv)
                    return
                app_id = unquote(path[len("/v1/dev/apps/") : -len("/unpublish")]).strip()
                STORE_DB.set_app_published(dev["id"], app_id, False)
                if want_kv:
                    self._send_bytes(200, b"ok=true\n", "text/plain; charset=utf-8")
                else:
                    self._send_json(200, {"ok": True, "app_id": app_id, "published": False})
                return

            self._send_error_payload(404, f"Not found: {path}", want_kv)
        except PermissionError as exc:
            self._send_error_payload(403, str(exc), want_kv)
        except LookupError as exc:
            self._send_error_payload(404, str(exc), want_kv)
        except ValueError as exc:
            self._send_error_payload(400, str(exc), want_kv)
        except Exception as exc:
            self._send_error_payload(500, f"Server error: {exc}", want_kv)

    def do_DELETE(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        path = parsed.path.rstrip("/") or "/"
        qs = parse_qs(parsed.query)
        want_kv = (qs.get("format", [""])[0] or "").strip().lower() == "kv"

        try:
            if path.startswith("/v1/dev/apps/"):
                dev = STORE_DB.authenticate_token(self._bearer_token())
                if not dev:
                    self._send_error_payload(401, "Developer authentication required", want_kv)
                    return
                app_id = unquote(path[len("/v1/dev/apps/") :]).strip()
                STORE_DB.delete_app(dev["id"], app_id)
                if want_kv:
                    self._send_bytes(200, b"ok=true\n", "text/plain; charset=utf-8")
                else:
                    self._send_json(200, {"ok": True, "deleted": app_id})
                return
            self._send_error_payload(404, f"Not found: {path}", want_kv)
        except PermissionError as exc:
            self._send_error_payload(403, str(exc), want_kv)
        except LookupError as exc:
            self._send_error_payload(404, str(exc), want_kv)
        except Exception as exc:
            self._send_error_payload(500, f"Server error: {exc}", want_kv)


def main() -> int:
    port = int(os.environ.get("PORT", "8080"))
    host = os.environ.get("HOST", "0.0.0.0")
    httpd = ThreadingHTTPServer((host, port), ArtanCloudHandler)
    print(
        f"[artan-cloud] Listening on http://{host}:{port} (releases={RELEASES_DIR}, data={DATA_DIR}, cdn={CDN_BASE_URL or 'local'})",
        flush=True,
    )
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        httpd.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
