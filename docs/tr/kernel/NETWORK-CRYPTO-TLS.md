# Durumlu TCP/IP, Çift Yığınlı IPv6 (NDP/SLAAC + ICMPv6), Saf Rust Kriptografi, TLS 1.3 X.509 Kök CA Doğrulama ve Ed25519

## 1. Çift Yığınlı Ağ Katmanı ve `.artdrv` NIC Sürücüleri

- **Ring 3 `.artdrv` NIC Sınıf Köprüsü (`kernel/src/drivers/net/mod.rs`):** Yalıtılmış sistem sürücüleri üzerinden tüm Ethernet II çerçevelerini çekirdek yığınına bağlar:
  1. **Intel `e1000` (`/System/Drivers/net_e1000.artdrv`)** — Gigabit MMIO + Bus-Master DMA (multicast `MPE` açık)
  2. **VirtIO-Net (`/System/Drivers/net_virtio.artdrv`)** — `1AF4:1000` / `1AF4:1041` Split Virtqueue
  3. **Realtek `RTL8139` / `RTL8169` / `RTL8168` (`/System/Drivers/net_rtl81xx.artdrv`)** — I/O ve MMIO C+ 64-bit tanımlayıcı halkaları
- **IPv4, Durumlu TCP ve Çift Yığınlı DNS (`tcp.rs`, `dns.rs`):** RFC 793/1122 3-yollu el sıkışma (`MSS=1460`), `64 KiB` kayan alım penceresi, sırasız paket birleştirme (OOO), üstel RTO yeniden iletim; RFC 1035 **`A` (IPv4)** ve **`AAAA` (IPv6, `QTYPE=28`)** TTL önbellekli DNS çözümleyici (RDNSS + `1.1.1.1` yedekli).
- **IPv6 Yığını (`kernel/src/drivers/net/ipv6.rs` — Faz 24A):**
  - EUI-64 bağlantı-yerel (`fe80::/64`) adres üretimi ve RFC 5952 kanonik `::` biçimlendirici/çözümleyici.
  - **ICMPv6 & NDP (`RS 133`, `RA 134`, `NS 135`, `NA 136`, Hop Limit `255`):** Otomatik **SLAAC** genel IPv6 öneki, yönlendirici keşfi, MTU ve **RFC 8106 RDNSS** DNS sunucusu öğrenimi; 32 girdili NDP komşu tablosu.
  - **ICMPv6 Echo (`ping6`)** ve IPv6 UDP (`udp6_exchange`).
- **Ring 3 Soket API'si:** `SYS_NET_OP (50)` (`STATUS`, `DHCP`, `PING`, `DNS_RESOLVE`, `TCP_*`, `UDP_EXCHANGE`, `HTTP_GET`, `NTP_SYNC`, `CRYPTO_VERIFY_PKG`, `IPV6_SLAAC`, `IPV6_PING`, `DNS_RESOLVE_AAAA`, `TLS_CA_COUNT`) ve `sdk/libartan/src/net.rs`.

## 2. Saf Rust Kriptografi, TLS 1.3 X.509 Kök CA Zinciri ve Ed25519

- **Sıfır Bağımlılıklı `#![no_std]` Kriptografi (`kernel/src/crypto/`):**
  - `sha256.rs`: FIPS 180-4 `SHA-256`, **`SHA-384`** ve `SHA-512`, `HMAC-SHA256`, `HKDF-SHA256`, RFC 8446 `HKDF-Expand-Label`
  - `chacha20.rs`: RFC 8439 `ChaCha20-Poly1305` AEAD
  - `aes_gcm.rs`: FIPS 197 `AES-128-GCM` AEAD
  - `x25519.rs`: 5×51-bit sabit zamanlı `X25519` ECDHE
  - `ed25519.rs`: RFC 8032 `Ed25519` imzalama ve doğrulama
  - `rsa.rs` *(Faz 24A)*: 1024–4096-bit CIOS Montgomery modüler üs alma, **RSASSA-PSS (`MGF1` SHA-256/384/512)** ve **RSASSA-PKCS1-v1_5** doğrulama
  - `p256.rs` *(Faz 24A)*: 4-limb Montgomery `Fp`/`Fn` + Renes–Costello–Batina tam projektif nokta toplama ile **NIST P-256 (`secp256r1`) ECDSA** doğrulama
  - `x509.rs` *(Faz 24A)*: Katı ASN.1 DER X.509v3 çözümleyici, saf Rust Base64/PEM Kök CA yükleyici (**`/System/Security/roots.ca`** — `*.run.app` Cloud Run TLS 1.3 için **Google Trust Services `GTS Root R1` / `R2`** dahil 26 genel WebPKI Kök CA + isteğe bağlı `/Data/System/custom_roots.ca`), `BasicConstraints` (`isCA`/`pathLen`), RFC 6125 **SAN** alan adı/joker karakter ve IP eşleştirme, CMOS/NTP UTC geçerlilik denetimi
  - `rng.rs`: Donanım entropili ChaCha20 CSPRNG
- **TLS 1.3 & HTTP/HTTPS (`tls.rs`, `http.rs`):** X25519 + `TLS_CHACHA20_POLY1305_SHA256` / `TLS_AES_128_GCM_SHA256`, SNI, tam X.509 sertifika zinciri doğrulaması, RFC 8446 §4.4.3 **`CertificateVerify`** kriptografik imza doğrulaması (`rsa_pss_rsae_sha256/384/512`, `ecdsa_secp256r1_sha256`, `ed25519`), `chunked` çözme, yönlendirme takibi ve 16 KiB `fs::write_file_chunk` parçalarıyla doğrudan AFS'ye akan, canlı SHA-256 + atomik ilerleme (`DownloadProgress`) destekli **`http::download_to_file()`**.
- **SNTP (`ntp.rs`) & Ed25519 Paket İmzalama (`pkg_sign.rs`):** `UDP/123` NTPv4 saat eşitlemesi, `.artapp`/`.artdrv` Ed25519 doğrulaması, imzalı OTA manifest (`ARTAN-UPDATE-ED25519-V1`) ve `.artupd` sistem güncelleme konteyneri (`ARTUPD-ED25519-V1`) CRC-32 + dosya bazlı SHA-256 + Ed25519 doğrulaması.

## 3. Ağ Yöneticisi Arayüzü ve Kabuk Komutları

- **Sistem Ayarları (`settings.artapp`):** Ethernet & Ağ Yöneticisi sayfasında IPv6 (NDP/SLAAC) anahtarı, canlı SLAAC/RDNSS durum kartı, **NDP Komşu Tablosu**, tek tıkla `DHCP` / `IPv6 SLAAC` / `Ping` / `Ping6` / `NTP` tanılama ve **TLS Sertifikaları ve Kök CA Deposu** alt sayfası.
- **Kabuk Komutları:**
  - `net [dns <ip> | metered | autodhcp | ipv6 <on|off> | slaac | ndp | tls <strict|relaxed> | certs]`
  - `dhcp` / `ping <host|ip>` / `ping6 [ipv6|host]`
  - `dns [-6] <alan_adi>` / `dns6 <alan_adi>` / `ntp [sunucu]`
  - `curl <http://... | https://...>` *(doğrulanan Kök CA ve TLS şifre paketini gösterir)*
  - `crypto <test | ca [list|reload] | sha256 <metin|yol> | verify <paket> | sign <paket> | keys | trust <ad> <hex>>`
