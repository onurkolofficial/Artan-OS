"""Zero-dependency SQLite3 storage, developer accounts, and ``*.artapp`` package inspector
for Artan Cloud (Application Store + Developer Portal).
"""

from __future__ import annotations

from datetime import datetime, timezone
import hashlib
import hmac
from pathlib import Path
import secrets
import sqlite3
import struct
import threading
import time
from typing import Any, Optional
import zlib

ARTAPP_MAGIC = b"ARTAPP\x00\x01"
ARTAPP_HEADER_SIZE = 32
ARTAPP_SECTION_SIZE = 32
SECTION_MANIFEST = 1
SECTION_ELF64 = 2
SECTION_ICON_PNG = 3
SECTION_SIGNATURE = 7
FLAG_SIGNED = 1 << 1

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

SESSION_TTL_SECS = 30 * 24 * 3600


def utc_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S")


def sanitize_pipe(text: str) -> str:
    return " ".join(
        text.replace("|", "/").replace("\r", " ").replace("\n", " ").split()
    )


def sanitize_line(text: str) -> str:
    return " ".join(text.replace("\r", " ").replace("\n", " ").split())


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


def _hash_password(password: str, salt_hex: str) -> str:
    dk = hashlib.pbkdf2_hmac(
        "sha256",
        password.encode("utf-8"),
        bytes.fromhex(salt_hex),
        120_000,
    )
    return dk.hex()


def inspect_artapp_bytes(raw: bytes) -> dict[str, Any]:
    """Validates an ``*.artapp`` binary container and extracts manifest, icon, and signature info."""
    if len(raw) < ARTAPP_HEADER_SIZE:
        raise ValueError("File is shorter than 32-byte .artapp header")
    if raw[0:8] != ARTAPP_MAGIC:
        raise ValueError("Invalid .artapp magic header (expected ARTAPP\\0\\x01)")

    version, arch, section_count, total_size, payload_crc32, flags = struct.unpack_from(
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

    manifest: dict[str, str] = {}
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
    app_ver = manifest.get("version", "1.0.0").strip() or "1.0.0"
    if not is_valid_version(app_ver):
        raise ValueError(f"Invalid manifest version: {app_ver!r}")

    signer_pubkey = ""
    if sig_bytes:
        if len(sig_bytes) != 96:
            raise ValueError(".artapp SIGNATURE section has invalid length")
        signer_pubkey = sig_bytes[:32].hex()
        if signer_pubkey == OFFICIAL_PUBKEY_HEX:
            sig_status = "Trusted (Artan Official)"
        else:
            sig_status = "Signed (Developer Key)"
    elif (flags & FLAG_SIGNED) != 0:
        raise ValueError(".artapp marked signed but SIGNATURE section is missing")
    else:
        sig_status = "Unsigned"

    return {
        "app_id": app_id,
        "name": manifest.get("name", app_id).strip() or app_id,
        "version": app_ver,
        "category": manifest.get("category", "Utilities").strip() or "Utilities",
        "author": manifest.get("author", "").strip(),
        "description": manifest.get("description", "").strip(),
        "permissions": manifest.get("permissions", "").strip(),
        "min_os_version": manifest.get("min_os_version", "1.0.0.2701").strip(),
        "arch": arch,
        "icon_png": icon_png,
        "signature_status": sig_status,
        "signer_pubkey": signer_pubkey,
        "package_size": len(raw),
        "package_sha256": hashlib.sha256(raw).hexdigest(),
    }


class StoreDatabase:
    """Thread-safe SQLite3 + filesystem store for Artan Cloud Store & Developer Accounts."""

    def __init__(self, data_dir: Path, db_path: Optional[Path] = None) -> None:
        self.data_dir = Path(data_dir).resolve()
        self.packages_dir = self.data_dir / "store_packages"
        self.icons_dir = self.data_dir / "store_icons"
        self.db_path = Path(db_path).resolve() if db_path else (self.data_dir / "artan_store.db")
        self.data_dir.mkdir(parents=True, exist_ok=True)
        self.packages_dir.mkdir(parents=True, exist_ok=True)
        self.icons_dir.mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()
        self._init_schema()

    def _connect(self) -> sqlite3.Connection:
        conn = sqlite3.connect(str(self.db_path), timeout=15.0)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA foreign_keys = ON")
        conn.execute("PRAGMA journal_mode = WAL")
        return conn

    def _init_schema(self) -> None:
        with self._lock, self._connect() as conn:
            conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS developers (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    handle TEXT UNIQUE NOT NULL,
                    display_name TEXT NOT NULL,
                    email TEXT UNIQUE NOT NULL,
                    password_salt TEXT NOT NULL,
                    password_hash TEXT NOT NULL,
                    bio TEXT NOT NULL DEFAULT '',
                    website TEXT NOT NULL DEFAULT '',
                    country TEXT NOT NULL DEFAULT '',
                    verified INTEGER NOT NULL DEFAULT 0,
                    ed25519_pubkey TEXT NOT NULL DEFAULT '',
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS dev_sessions (
                    token TEXT PRIMARY KEY,
                    developer_id INTEGER NOT NULL REFERENCES developers(id) ON DELETE CASCADE,
                    created_at TEXT NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS apps (
                    app_id TEXT PRIMARY KEY,
                    developer_id INTEGER NOT NULL REFERENCES developers(id) ON DELETE CASCADE,
                    name TEXT NOT NULL,
                    category TEXT NOT NULL,
                    summary TEXT NOT NULL,
                    description TEXT NOT NULL,
                    changelog TEXT NOT NULL DEFAULT '',
                    latest_version TEXT NOT NULL,
                    min_os_version TEXT NOT NULL DEFAULT '1.0.0.2701',
                    permissions TEXT NOT NULL DEFAULT '',
                    website TEXT NOT NULL DEFAULT '',
                    package_filename TEXT NOT NULL,
                    package_size INTEGER NOT NULL,
                    package_sha256 TEXT NOT NULL,
                    signature_status TEXT NOT NULL,
                    signer_pubkey TEXT NOT NULL DEFAULT '',
                    has_icon INTEGER NOT NULL DEFAULT 0,
                    downloads INTEGER NOT NULL DEFAULT 0,
                    published INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS app_releases (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    app_id TEXT NOT NULL REFERENCES apps(app_id) ON DELETE CASCADE,
                    version TEXT NOT NULL,
                    changelog TEXT NOT NULL DEFAULT '',
                    package_filename TEXT NOT NULL,
                    package_size INTEGER NOT NULL,
                    package_sha256 TEXT NOT NULL,
                    signature_status TEXT NOT NULL,
                    released_at TEXT NOT NULL,
                    UNIQUE(app_id, version)
                );
                """
            )

    def _issue_session_locked(self, conn: sqlite3.Connection, dev_id: int) -> str:
        token = secrets.token_hex(32)
        now = int(time.time())
        conn.execute(
            "INSERT INTO dev_sessions(token, developer_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
            (token, dev_id, utc_iso(), now + SESSION_TTL_SECS),
        )
        return token

    def _dev_public_dict(self, row: sqlite3.Row, stats: tuple[int, int] | None = None) -> dict[str, Any]:
        app_cnt, dl_sum = stats if stats is not None else (0, 0)
        return {
            "id": int(row["id"]),
            "handle": row["handle"],
            "display_name": row["display_name"],
            "bio": row["bio"],
            "website": row["website"],
            "country": row["country"],
            "verified": bool(row["verified"]),
            "ed25519_pubkey": row["ed25519_pubkey"],
            "created_at": row["created_at"],
            "app_count": int(app_cnt),
            "total_downloads": int(dl_sum),
        }

    def _dev_stats_locked(self, conn: sqlite3.Connection, dev_id: int) -> tuple[int, int]:
        r = conn.execute(
            "SELECT COUNT(*) AS cnt, COALESCE(SUM(downloads), 0) AS dls FROM apps WHERE developer_id = ? AND published = 1",
            (dev_id,),
        ).fetchone()
        return (int(r["cnt"]), int(r["dls"])) if r else (0, 0)

    def register_developer(
        self,
        *,
        handle: str,
        display_name: str,
        email: str,
        password: str,
        bio: str = "",
        website: str = "",
        country: str = "",
        ed25519_pubkey: str = "",
    ) -> dict[str, Any]:
        clean_handle = handle.strip().lower()
        clean_email = email.strip().lower()
        clean_name = sanitize_line(display_name) or clean_handle
        if not is_valid_handle(clean_handle):
            raise ValueError("Handle must be 3-24 lowercase letters, digits, '_' or '-'")
        if "@" not in clean_email or "." not in clean_email.split("@", 1)[-1]:
            raise ValueError("Invalid email address")
        if len(password) < 6:
            raise ValueError("Password must be at least 6 characters")
        pk = ed25519_pubkey.strip().lower()
        if pk and (len(pk) != 64 or any(c not in "0123456789abcdef" for c in pk)):
            raise ValueError("ed25519_pubkey must be 64 hex characters")

        salt = secrets.token_hex(16)
        pw_hash = _hash_password(password, salt)
        verified = 1 if pk == OFFICIAL_PUBKEY_HEX else 0
        now = utc_iso()

        with self._lock, self._connect() as conn:
            try:
                cur = conn.execute(
                    """
                    INSERT INTO developers
                    (handle, display_name, email, password_salt, password_hash, bio, website, country, verified, ed25519_pubkey, created_at)
                    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                    """,
                    (
                        clean_handle,
                        clean_name,
                        clean_email,
                        salt,
                        pw_hash,
                        sanitize_line(bio)[:240],
                        sanitize_line(website)[:160],
                        sanitize_line(country)[:48],
                        verified,
                        pk,
                        now,
                    ),
                )
            except sqlite3.IntegrityError as exc:
                raise ValueError("Developer handle or email is already registered") from exc
            dev_id = int(cur.lastrowid)
            token = self._issue_session_locked(conn, dev_id)
            row = conn.execute("SELECT * FROM developers WHERE id = ?", (dev_id,)).fetchone()
            out = self._dev_public_dict(row, (0, 0))
            out["email"] = row["email"]
            out["token"] = token
            return out

    def login_developer(self, identifier: str, password: str) -> dict[str, Any]:
        ident = identifier.strip().lower()
        if not ident or not password:
            raise ValueError("Identifier and password are required")
        with self._lock, self._connect() as conn:
            row = conn.execute(
                "SELECT * FROM developers WHERE handle = ? OR email = ?",
                (ident, ident),
            ).fetchone()
            if not row:
                raise PermissionError("Invalid developer credentials")
            calc = _hash_password(password, row["password_salt"])
            if not hmac.compare_digest(calc, row["password_hash"]):
                raise PermissionError("Invalid developer credentials")
            token = self._issue_session_locked(conn, int(row["id"]))
            stats = self._dev_stats_locked(conn, int(row["id"]))
            out = self._dev_public_dict(row, stats)
            out["email"] = row["email"]
            out["token"] = token
            return out

    def logout_token(self, token: str) -> None:
        with self._lock, self._connect() as conn:
            conn.execute("DELETE FROM dev_sessions WHERE token = ?", (token.strip(),))

    def authenticate_token(self, token: str) -> Optional[dict[str, Any]]:
        t = token.strip()
        if not t:
            return None
        now = int(time.time())
        with self._lock, self._connect() as conn:
            row = conn.execute(
                """
                SELECT d.* FROM dev_sessions s
                JOIN developers d ON d.id = s.developer_id
                WHERE s.token = ? AND s.expires_at > ?
                """,
                (t, now),
            ).fetchone()
            if not row:
                return None
            stats = self._dev_stats_locked(conn, int(row["id"]))
            out = self._dev_public_dict(row, stats)
            out["email"] = row["email"]
            return out

    def update_developer_profile(
        self,
        dev_id: int,
        *,
        display_name: Optional[str] = None,
        bio: Optional[str] = None,
        website: Optional[str] = None,
        country: Optional[str] = None,
        ed25519_pubkey: Optional[str] = None,
    ) -> dict[str, Any]:
        with self._lock, self._connect() as conn:
            row = conn.execute("SELECT * FROM developers WHERE id = ?", (dev_id,)).fetchone()
            if not row:
                raise LookupError("Developer account not found")
            new_name = sanitize_line(display_name) if display_name is not None and display_name.strip() else row["display_name"]
            new_bio = sanitize_line(bio)[:240] if bio is not None else row["bio"]
            new_web = sanitize_line(website)[:160] if website is not None else row["website"]
            new_country = sanitize_line(country)[:48] if country is not None else row["country"]
            new_pk = row["ed25519_pubkey"]
            new_ver = int(row["verified"])
            if ed25519_pubkey is not None:
                pk = ed25519_pubkey.strip().lower()
                if pk and (len(pk) != 64 or any(c not in "0123456789abcdef" for c in pk)):
                    raise ValueError("ed25519_pubkey must be 64 hex characters")
                new_pk = pk
                if pk == OFFICIAL_PUBKEY_HEX:
                    new_ver = 1
            conn.execute(
                """
                UPDATE developers
                SET display_name = ?, bio = ?, website = ?, country = ?, ed25519_pubkey = ?, verified = ?
                WHERE id = ?
                """,
                (new_name, new_bio, new_web, new_country, new_pk, new_ver, dev_id),
            )
            updated = conn.execute("SELECT * FROM developers WHERE id = ?", (dev_id,)).fetchone()
            stats = self._dev_stats_locked(conn, dev_id)
            out = self._dev_public_dict(updated, stats)
            out["email"] = updated["email"]
            return out

    def publish_app(
        self,
        dev_id: int,
        raw_bytes: bytes,
        *,
        summary_override: str = "",
        description_override: str = "",
        category_override: str = "",
        changelog: str = "",
        website: str = "",
    ) -> dict[str, Any]:
        meta = inspect_artapp_bytes(raw_bytes)
        app_id = meta["app_id"]
        ver = meta["version"]
        name = sanitize_line(meta["name"])
        cat = sanitize_line(category_override) or sanitize_line(meta["category"]) or "Utilities"
        if cat not in VALID_CATEGORIES:
            cat = "Utilities"
        desc = sanitize_line(description_override) or sanitize_line(meta["description"]) or f"{name} for Artan OS"
        summary = sanitize_line(summary_override) or desc[:120]
        chg = sanitize_line(changelog) or f"Release v{ver}"
        web = sanitize_line(website)[:160]
        pkg_filename = f"{ver}.artapp"
        now = utc_iso()

        with self._lock, self._connect() as conn:
            existing = conn.execute(
                "SELECT developer_id FROM apps WHERE app_id = ?", (app_id,)
            ).fetchone()
            if existing and int(existing["developer_id"]) != dev_id:
                raise PermissionError(
                    f"Application ID '{app_id}' is owned by another developer"
                )

            app_dir = self.packages_dir / app_id
            app_dir.mkdir(parents=True, exist_ok=True)
            (app_dir / pkg_filename).write_bytes(raw_bytes)

            has_icon = 0
            if meta["icon_png"]:
                (self.icons_dir / f"{app_id}.png").write_bytes(meta["icon_png"])
                has_icon = 1

            if existing:
                conn.execute(
                    """
                    UPDATE apps SET
                        name = ?, category = ?, summary = ?, description = ?, changelog = ?,
                        latest_version = ?, min_os_version = ?, permissions = ?,
                        website = CASE WHEN ? != '' THEN ? ELSE website END,
                        package_filename = ?, package_size = ?, package_sha256 = ?,
                        signature_status = ?, signer_pubkey = ?,
                        has_icon = CASE WHEN ? = 1 THEN 1 ELSE has_icon END,
                        published = 1, updated_at = ?
                    WHERE app_id = ?
                    """,
                    (
                        name,
                        cat,
                        summary,
                        desc,
                        chg,
                        ver,
                        meta["min_os_version"],
                        meta["permissions"],
                        web,
                        web,
                        pkg_filename,
                        meta["package_size"],
                        meta["package_sha256"],
                        meta["signature_status"],
                        meta["signer_pubkey"],
                        has_icon,
                        now,
                        app_id,
                    ),
                )
            else:
                conn.execute(
                    """
                    INSERT INTO apps (
                        app_id, developer_id, name, category, summary, description, changelog,
                        latest_version, min_os_version, permissions, website,
                        package_filename, package_size, package_sha256,
                        signature_status, signer_pubkey, has_icon, downloads, published,
                        created_at, updated_at
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 1, ?, ?)
                    """,
                    (
                        app_id,
                        dev_id,
                        name,
                        cat,
                        summary,
                        desc,
                        chg,
                        ver,
                        meta["min_os_version"],
                        meta["permissions"],
                        web,
                        pkg_filename,
                        meta["package_size"],
                        meta["package_sha256"],
                        meta["signature_status"],
                        meta["signer_pubkey"],
                        has_icon,
                        now,
                        now,
                    ),
                )

            conn.execute(
                """
                INSERT INTO app_releases (
                    app_id, version, changelog, package_filename, package_size,
                    package_sha256, signature_status, released_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(app_id, version) DO UPDATE SET
                    changelog = excluded.changelog,
                    package_filename = excluded.package_filename,
                    package_size = excluded.package_size,
                    package_sha256 = excluded.package_sha256,
                    signature_status = excluded.signature_status,
                    released_at = excluded.released_at
                """,
                (
                    app_id,
                    ver,
                    chg,
                    pkg_filename,
                    meta["package_size"],
                    meta["package_sha256"],
                    meta["signature_status"],
                    now,
                ),
            )

        return self.get_app_detail(app_id, include_unpublished=True) or {}

    def update_app_meta(
        self,
        dev_id: int,
        app_id: str,
        *,
        summary: Optional[str] = None,
        description: Optional[str] = None,
        category: Optional[str] = None,
        changelog: Optional[str] = None,
        website: Optional[str] = None,
        published: Optional[bool] = None,
    ) -> dict[str, Any]:
        with self._lock, self._connect() as conn:
            row = conn.execute("SELECT * FROM apps WHERE app_id = ?", (app_id,)).fetchone()
            if not row:
                raise LookupError("Application not found")
            if int(row["developer_id"]) != dev_id:
                raise PermissionError("You do not own this application")
            new_sum = sanitize_line(summary) if summary is not None and summary.strip() else row["summary"]
            new_desc = sanitize_line(description) if description is not None and description.strip() else row["description"]
            new_cat = row["category"]
            if category is not None and category.strip() in VALID_CATEGORIES:
                new_cat = category.strip()
            new_chg = sanitize_line(changelog) if changelog is not None else row["changelog"]
            new_web = sanitize_line(website)[:160] if website is not None else row["website"]
            new_pub = int(row["published"]) if published is None else (1 if published else 0)
            conn.execute(
                """
                UPDATE apps
                SET summary = ?, description = ?, category = ?, changelog = ?, website = ?, published = ?, updated_at = ?
                WHERE app_id = ?
                """,
                (new_sum, new_desc, new_cat, new_chg, new_web, new_pub, utc_iso(), app_id),
            )
        return self.get_app_detail(app_id, include_unpublished=True) or {}

    def set_app_published(self, dev_id: int, app_id: str, published: bool) -> None:
        self.update_app_meta(dev_id, app_id, published=published)

    def delete_app(self, dev_id: int, app_id: str) -> None:
        with self._lock, self._connect() as conn:
            row = conn.execute(
                "SELECT developer_id FROM apps WHERE app_id = ?", (app_id,)
            ).fetchone()
            if not row:
                raise LookupError("Application not found")
            if int(row["developer_id"]) != dev_id:
                raise PermissionError("You do not own this application")
            conn.execute("DELETE FROM apps WHERE app_id = ?", (app_id,))
        app_dir = self.packages_dir / app_id
        if app_dir.is_dir():
            for child in app_dir.iterdir():
                try:
                    child.unlink()
                except OSError:
                    pass
            try:
                app_dir.rmdir()
            except OSError:
                pass
        icon_p = self.icons_dir / f"{app_id}.png"
        if icon_p.is_file():
            try:
                icon_p.unlink()
            except OSError:
                pass

    def _app_row_to_dict(self, row: sqlite3.Row) -> dict[str, Any]:
        app_id = row["app_id"]
        ver = row["latest_version"]
        return {
            "app_id": app_id,
            "name": row["name"],
            "version": ver,
            "category": row["category"],
            "summary": row["summary"],
            "description": row["description"],
            "changelog": row["changelog"],
            "min_os_version": row["min_os_version"],
            "permissions": row["permissions"],
            "website": row["website"],
            "developer_handle": row["dev_handle"],
            "developer_name": row["dev_name"],
            "developer_verified": bool(row["dev_verified"]),
            "package_url": f"/v1/store/packages/{app_id}/{ver}.artapp",
            "icon_url": f"/v1/store/icons/{app_id}.png" if row["has_icon"] else "",
            "has_icon": bool(row["has_icon"]),
            "package_size": int(row["package_size"]),
            "package_sha256": row["package_sha256"],
            "signature_status": row["signature_status"],
            "signer_pubkey": row["signer_pubkey"],
            "downloads": int(row["downloads"]),
            "published": bool(row["published"]),
            "created_at": row["created_at"],
            "updated_at": row["updated_at"],
        }

    def list_catalog(
        self,
        *,
        query: str = "",
        category: str = "",
        developer: str = "",
    ) -> list[dict[str, Any]]:
        clauses = ["a.published = 1"]
        params: list[Any] = []
        if category.strip() and not category.strip().lower() == "all":
            clauses.append("LOWER(a.category) = LOWER(?)")
            params.append(category.strip())
        if developer.strip():
            clauses.append("LOWER(d.handle) = LOWER(?)")
            params.append(developer.strip())
        if query.strip():
            q = f"%{query.strip().lower()}%"
            clauses.append(
                "(LOWER(a.name) LIKE ? OR LOWER(a.app_id) LIKE ? OR LOWER(a.summary) LIKE ? OR LOWER(d.display_name) LIKE ?)"
            )
            params.extend([q, q, q, q])

        sql = f"""
            SELECT a.*, d.handle AS dev_handle, d.display_name AS dev_name, d.verified AS dev_verified
            FROM apps a
            JOIN developers d ON d.id = a.developer_id
            WHERE {' AND '.join(clauses)}
            ORDER BY a.downloads DESC, a.updated_at DESC
        """
        with self._lock, self._connect() as conn:
            rows = conn.execute(sql, params).fetchall()
            return [self._app_row_to_dict(r) for r in rows]

    def list_dev_apps(self, dev_id: int) -> list[dict[str, Any]]:
        sql = """
            SELECT a.*, d.handle AS dev_handle, d.display_name AS dev_name, d.verified AS dev_verified
            FROM apps a
            JOIN developers d ON d.id = a.developer_id
            WHERE a.developer_id = ?
            ORDER BY a.updated_at DESC
        """
        with self._lock, self._connect() as conn:
            rows = conn.execute(sql, (dev_id,)).fetchall()
            return [self._app_row_to_dict(r) for r in rows]

    def get_app_detail(
        self, app_id: str, include_unpublished: bool = False
    ) -> Optional[dict[str, Any]]:
        sql = """
            SELECT a.*, d.handle AS dev_handle, d.display_name AS dev_name, d.verified AS dev_verified
            FROM apps a
            JOIN developers d ON d.id = a.developer_id
            WHERE LOWER(a.app_id) = LOWER(?)
        """
        if not include_unpublished:
            sql += " AND a.published = 1"
        with self._lock, self._connect() as conn:
            row = conn.execute(sql, (app_id.strip(),)).fetchone()
            if not row:
                return None
            out = self._app_row_to_dict(row)
            rels = conn.execute(
                "SELECT version, changelog, package_size, package_sha256, signature_status, released_at FROM app_releases WHERE app_id = ? ORDER BY id DESC",
                (row["app_id"],),
            ).fetchall()
            out["releases"] = [
                {
                    "version": r["version"],
                    "changelog": r["changelog"],
                    "package_size": int(r["package_size"]),
                    "package_sha256": r["package_sha256"],
                    "signature_status": r["signature_status"],
                    "released_at": r["released_at"],
                }
                for r in rels
            ]
            return out

    def list_developers(self) -> list[dict[str, Any]]:
        with self._lock, self._connect() as conn:
            rows = conn.execute(
                """
                SELECT d.*,
                       COUNT(a.app_id) AS app_count,
                       COALESCE(SUM(a.downloads), 0) AS total_downloads
                FROM developers d
                LEFT JOIN apps a ON a.developer_id = d.id AND a.published = 1
                GROUP BY d.id
                ORDER BY d.verified DESC, total_downloads DESC, app_count DESC, d.created_at ASC
                """
            ).fetchall()
            return [
                self._dev_public_dict(r, (int(r["app_count"]), int(r["total_downloads"])))
                for r in rows
            ]

    def get_developer_page(self, handle: str) -> Optional[dict[str, Any]]:
        with self._lock, self._connect() as conn:
            row = conn.execute(
                "SELECT * FROM developers WHERE LOWER(handle) = LOWER(?)",
                (handle.strip(),),
            ).fetchone()
            if not row:
                return None
            stats = self._dev_stats_locked(conn, int(row["id"]))
            profile = self._dev_public_dict(row, stats)
            app_rows = conn.execute(
                """
                SELECT a.*, d.handle AS dev_handle, d.display_name AS dev_name, d.verified AS dev_verified
                FROM apps a
                JOIN developers d ON d.id = a.developer_id
                WHERE a.developer_id = ? AND a.published = 1
                ORDER BY a.downloads DESC, a.updated_at DESC
                """,
                (int(row["id"]),),
            ).fetchall()
            profile["apps"] = [self._app_row_to_dict(r) for r in app_rows]
            return profile

    def increment_downloads(self, app_id: str) -> None:
        with self._lock, self._connect() as conn:
            conn.execute(
                "UPDATE apps SET downloads = downloads + 1 WHERE LOWER(app_id) = LOWER(?)",
                (app_id.strip(),),
            )

    def resolve_package_path(self, app_id: str, filename: str) -> Optional[Path]:
        if not is_valid_app_id(app_id):
            return None
        if not filename or "/" in filename or "\\" in filename or ".." in filename:
            return None
        p = (self.packages_dir / app_id / filename).resolve()
        try:
            p.relative_to(self.packages_dir)
        except ValueError:
            return None
        return p if p.is_file() else None

    def resolve_icon_path(self, app_id: str) -> Optional[Path]:
        if not is_valid_app_id(app_id):
            return None
        p = (self.icons_dir / f"{app_id}.png").resolve()
        try:
            p.relative_to(self.icons_dir)
        except ValueError:
            return None
        return p if p.is_file() else None
