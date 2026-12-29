# Stateful TCP/IP, Dual-Stack IPv6 (NDP/SLAAC + ICMPv6), Pure-Rust Crypto, TLS 1.3 X.509 Root CA Verification & Ed25519

## 1. Dual-Stack Network Layer & `.artdrv` NIC Drivers

- **Ring 3 `.artdrv` NIC Class Bridge (`kernel/src/drivers/net/mod.rs`):** Connects crash-isolated system NIC drivers directly to the kernel network stack:
  1. **Intel `e1000` (`/System/Drivers/net_e1000.artdrv`)** — Gigabit MMIO + Bus-Master DMA (multicast `MPE` enabled)
  2. **VirtIO-Net (`/System/Drivers/net_virtio.artdrv`)** — `1AF4:1000` / `1AF4:1041` Split Virtqueues
  3. **Realtek `RTL8139` / `RTL8169` / `RTL8168` (`/System/Drivers/net_rtl81xx.artdrv`)** — I/O and MMIO C+ 64-bit descriptor rings
- **IPv4, Stateful TCP & Dual-Stack DNS (`tcp.rs`, `dns.rs`):** RFC 793/1122 3-way handshake (`MSS=1460`), `64 KiB` sliding RX window, out-of-order reassembly, exponential-backoff RTO; RFC 1035 **`A` (IPv4)** and **`AAAA` (IPv6, `QTYPE=28`)** TTL-cached resolver (RDNSS + `1.1.1.1` fallback).
- **IPv6 Stack (`kernel/src/drivers/net/ipv6.rs` — Phase 24A):**
  - EUI-64 link-local (`fe80::/64`) addressing and canonical RFC 5952 `::` formatter/parser.
  - **ICMPv6 & NDP (`RS 133`, `RA 134`, `NS 135`, `NA 136`, Hop Limit `255`):** Automatic **SLAAC** global IPv6 prefix configuration, router discovery, MTU, and **RFC 8106 RDNSS** DNS server discovery; 32-entry NDP neighbor table.
  - **ICMPv6 Echo (`ping6`)** and IPv6 UDP (`udp6_exchange`).
- **Ring 3 Socket API:** `SYS_NET_OP (50)` (`STATUS`, `DHCP`, `PING`, `DNS_RESOLVE`, `TCP_*`, `UDP_EXCHANGE`, `HTTP_GET`, `NTP_SYNC`, `CRYPTO_VERIFY_PKG`, `IPV6_SLAAC`, `IPV6_PING`, `DNS_RESOLVE_AAAA`, `TLS_CA_COUNT`) and `sdk/libartan/src/net.rs`.

## 2. Pure-Rust Cryptography, TLS 1.3 X.509 Root CA Chain & Ed25519

- **Zero-Dependency `#![no_std]` Crypto (`kernel/src/crypto/`):**
  - `sha256.rs`: FIPS 180-4 `SHA-256`, **`SHA-384`**, and `SHA-512`, `HMAC-SHA256`, `HKDF-SHA256`, RFC 8446 `HKDF-Expand-Label`
  - `chacha20.rs`: RFC 8439 `ChaCha20-Poly1305` AEAD
  - `aes_gcm.rs`: FIPS 197 `AES-128-GCM` AEAD
  - `x25519.rs`: 5×51-bit constant-time `X25519` ECDHE
  - `ed25519.rs`: RFC 8032 `Ed25519` signing and verification
  - `rsa.rs` *(Phase 24A)*: 1024–4096-bit CIOS Montgomery modular exponentiation, **RSASSA-PSS (`MGF1` SHA-256/384/512)**, and **RSASSA-PKCS1-v1_5** verification
  - `p256.rs` *(Phase 24A)*: 4-limb Montgomery `Fp`/`Fn` + Renes–Costello–Batina complete projective addition for **NIST P-256 (`secp256r1`) ECDSA** verification
  - `x509.rs` *(Phase 24A)*: Strict ASN.1 DER X.509v3 parser, pure-Rust Base64/PEM Root CA loader (**`/System/Security/roots.ca`** — 26 public WebPKI Root CAs including **Google Trust Services `GTS Root R1` / `R2`** for `*.run.app` Cloud Run TLS 1.3 + optional `/Data/System/custom_roots.ca`), `BasicConstraints` (`isCA`/`pathLen`), RFC 6125 **SAN** hostname/wildcard and IP matching, and CMOS/NTP UTC validity enforcement
  - `rng.rs`: Hardware-seeded ChaCha20 CSPRNG
- **TLS 1.3 & HTTP/HTTPS (`tls.rs`, `http.rs`):** X25519 + `TLS_CHACHA20_POLY1305_SHA256` / `TLS_AES_128_GCM_SHA256`, SNI, full X.509 certificate chain validation, RFC 8446 §4.4.3 cryptographic **`CertificateVerify`** verification (`rsa_pss_rsae_sha256/384/512`, `ecdsa_secp256r1_sha256`, `ed25519`), chunked decoding, redirect following, and **`http::download_to_file()`** streaming directly into AFS via 16 KiB `fs::write_file_chunk` writes with incremental SHA-256 and atomic progress telemetry (`DownloadProgress`).
- **SNTP (`ntp.rs`) & Ed25519 Package Signing (`pkg_sign.rs`):** `UDP/123` NTPv4 wall-clock sync, `.artapp`/`.artdrv` Ed25519 verification, signed OTA manifest (`ARTAN-UPDATE-ED25519-V1`) verification, and `.artupd` binary container (`ARTUPD-ED25519-V1`) CRC-32 + per-file SHA-256 + Ed25519 verification.

## 3. Network Manager UI & Shell Commands

- **System Settings (`settings.artapp`):** Ethernet & Network Manager page with IPv6 (NDP/SLAAC) toggle, live SLAAC/RDNSS status card, **NDP Neighbor Table**, one-click `DHCP` / `IPv6 SLAAC` / `Ping` / `Ping6` / `NTP` diagnostics, and dedicated **TLS Certificates & Root CAs** subpage.
- **Shell Commands:**
  - `net [dns <ip> | metered | autodhcp | ipv6 <on|off> | slaac | ndp | tls <strict|relaxed> | certs]`
  - `dhcp` / `ping <host|ip>` / `ping6 [ipv6|host]`
  - `dns [-6] <hostname>` / `dns6 <hostname>` / `ntp [server]`
  - `curl <http://... | https://...>` *(displays verified Root CA and TLS cipher suite)*
  - `crypto <test | ca [list|reload] | sha256 <text|path> | verify <pkg> | sign <pkg> | keys | trust <name> <hex>>`
