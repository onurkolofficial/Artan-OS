# Phase 18A & 18B — Stateful TCP/IP, Multi-NIC Drivers, Pure-Rust Crypto, TLS 1.3 / HTTPS & Ed25519 Package Signing

## 1. Network Stack & Multi-NIC Drivers (Phase 18A)

- **Unified `NicBackend` (`kernel/src/drivers/net/mod.rs`):** Discovers PCI network controllers (`0x02`) in priority order:
  1. **Intel `e1000` (`e1000.rs`)** — Gigabit MMIO + Bus-Master DMA
  2. **VirtIO-Net (`virtio_net.rs`)** — `1AF4:1000` / `1AF4:1041` Split Virtqueues (RX `0` / TX `1`, `10 B` `virtio_net_hdr`)
  3. **Realtek `RTL8139` / `RTL8169` / `RTL8168` (`rtl81xx.rs`)** — `RTL8139` I/O BAR0 + 8 KiB wrap RX ring / 4 TX descriptors and `RTL8169/8168` MMIO C+ 64-bit descriptor rings
- **Stateful TCP (`kernel/src/drivers/net/tcp.rs`):** RFC 793/1122 3-way handshake (`SYN -> SYN+ACK -> ACK`, `MSS=1460`), `64 KiB` sliding RX window, out-of-order reassembly, `1400 B` MSS chunking, exponential-backoff RTO retransmission, and automatic socket reclamation on process exit (`exit` / `kill`).
- **DNS Resolver (`kernel/src/drivers/net/dns.rs`):** RFC 1035 Type `A` queries, compressed label decoding, 32-entry TTL cache, and automatic `1.1.1.1` fallback.
- **Ring 3 Socket API:** `SYS_NET_OP (50)` (`shared/src/lib.rs`, `kernel/src/arch/syscall.rs`) and `sdk/libartan/src/net.rs` (`status`, `dhcp`, `ping`, `resolve`, `TcpStream`, `udp_exchange`, `http_get`, `ntp_sync`, `verify_package_signature`).

## 2. Pure-Rust Cryptography, TLS 1.3 / HTTPS, SNTP & Ed25519 Signing (Phase 18B)

- **Zero-Dependency `#![no_std]` Crypto (`kernel/src/crypto/`):**
  - `sha256.rs`: FIPS 180-4 `SHA-256` & `SHA-512`, `HMAC-SHA256`, `HKDF-SHA256`, RFC 8446 `HKDF-Expand-Label`
  - `chacha20.rs`: RFC 8439 `ChaCha20` + radix-$2^{26}$ `Poly1305` AEAD
  - `aes_gcm.rs`: FIPS 197 `AES-128` + NIST SP 800-38D `GF(2^128)` `AES-128-GCM` AEAD
  - `x25519.rs`: 5×51-bit constant-time $GF(2^{255}-19)$ + RFC 7748 `X25519` ECDHE
  - `ed25519.rs`: RFC 8032 `Ed25519` key generation, signing, and verification
  - `rng.rs`: Hardware-seeded (`RDRAND` / `RDTSC` / HPET / RTC / MAC) fast-key-erasure ChaCha20 CSPRNG
- **TLS 1.3 & HTTP/HTTPS (`tls.rs`, `http.rs`):** X25519 + `TLS_CHACHA20_POLY1305_SHA256 (0x1303)` and `TLS_AES_128_GCM_SHA256 (0x1301)`, SNI, X.509 CN extraction, chunked decoding, and 301/302/307/308 redirect following.
- **SNTP (`ntp.rs`):** Queries NTPv4 (`UDP/123`) and re-anchors `drivers/rtc.rs` via `sync_from_utc_epoch`.
- **Ed25519 `.artapp` Signing (`pkg_sign.rs`, `shared/src/artapp.rs`):** `section_kind::SIGNATURE (7)` (`pubkey[32] || sig[64]`) and `ARTAPP_FLAG_SIGNED (1 << 1)`. Both `scripts/lib/artapp_packer.py` and `scripts/dotnet/ArtAppPacker.cs` produce identical Ed25519-signed containers; the kernel verifies every package at discovery, rejects tampered signatures, and supports custom developer keys in `/Data/System/trusted_keys.cfg`.

## 3. Shell Commands

- `net` / `dhcp` / `ping <host|ip>`
- `dns <hostname>`
- `ntp [server]`
- `curl <http://... | https://...>`
- `crypto <test | sha256 <text|path> | verify <pkg> | sign <pkg> | keys | trust <name> <hex>>`
- `artapp <list | info <pkg>>` (displays Ed25519 trust classification)
