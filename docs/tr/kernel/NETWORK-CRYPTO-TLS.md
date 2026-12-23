# Faz 18A & 18B — Durumlu TCP/IP, Çoklu NIC Sürücüleri, Saf Rust Kriptografi, TLS 1.3 / HTTPS ve Ed25519 Paket İmzalama

## 1. Ağ Katmanı ve Ek NIC Sürücüleri (Faz 18A)

- **Birleşik `NicBackend` (`kernel/src/drivers/net/mod.rs`):** PCI ağ denetleyicilerini (`0x02`) sırasıyla tarar:
  1. **Intel `e1000` (`e1000.rs`)** — Gigabit MMIO + Bus-Master DMA
  2. **VirtIO-Net (`virtio_net.rs`)** — `1AF4:1000` / `1AF4:1041` Split Virtqueue (RX `0` / TX `1`, `10 B` `virtio_net_hdr`)
  3. **Realtek `RTL8139` / `RTL8169` / `RTL8168` (`rtl81xx.rs`)** — `RTL8139` I/O BAR0 + 8 KiB wrap RX halkası / 4 TX tanımlayıcı ve `RTL8169/8168` MMIO C+ 64-bit tanımlayıcı halkaları
- **Durumlu TCP (`kernel/src/drivers/net/tcp.rs`):** RFC 793/1122 3-yollu el sıkışma (`SYN -> SYN+ACK -> ACK`, `MSS=1460`), `64 KiB` kayan alım penceresi, sırasız paket birleştirme (OOO), `1400 B` MSS parçalama, üstel geri çekilmeli RTO yeniden iletim ve süreç kapanışında (`exit` / `kill`) otomatik soket temizliği.
- **DNS Çözümleyici (`kernel/src/drivers/net/dns.rs`):** RFC 1035 Type `A` sorguları, sıkıştırılmış alan adı çözümleme, 32 girdili TTL önbellek ve ikincil `1.1.1.1` yedeği.
- **Ring 3 Soket API'si:** `SYS_NET_OP (50)` (`shared/src/lib.rs`, `kernel/src/arch/syscall.rs`) ve `sdk/libartan/src/net.rs` (`status`, `dhcp`, `ping`, `resolve`, `TcpStream`, `udp_exchange`, `http_get`, `ntp_sync`, `verify_package_signature`).

## 2. Kriptografi, TLS 1.3 / HTTPS, SNTP ve Ed25519 İmzalama (Faz 18B)

- **Saf `#![no_std]` Kriptografi (`kernel/src/crypto/`):**
  - `sha256.rs`: FIPS 180-4 `SHA-256` & `SHA-512`, `HMAC-SHA256`, `HKDF-SHA256`, RFC 8446 `HKDF-Expand-Label`
  - `chacha20.rs`: RFC 8439 `ChaCha20` + radix-$2^{26}$ `Poly1305` AEAD
  - `aes_gcm.rs`: FIPS 197 `AES-128` + NIST SP 800-38D `GF(2^128)` `AES-128-GCM` AEAD
  - `x25519.rs`: 5×51-bit sabit zamanlı $GF(2^{255}-19)$ + RFC 7748 `X25519` ECDHE
  - `ed25519.rs`: RFC 8032 `Ed25519` anahtar üretimi, imzalama ve doğrulama
  - `rng.rs`: `RDRAND` / `RDTSC` / HPET / RTC / MAC entropili hızlı-anahtar-silmeli ChaCha20 CSPRNG
- **TLS 1.3 & HTTP/HTTPS (`tls.rs`, `http.rs`):** X25519 + `TLS_CHACHA20_POLY1305_SHA256 (0x1303)` ve `TLS_AES_128_GCM_SHA256 (0x1301)`, SNI, X.509 CN çıkarımı, `chunked` çözme ve 301/302/307/308 yönlendirme takibi.
- **SNTP (`ntp.rs`):** `UDP/123` NTPv4 zaman sorgusu ile `drivers/rtc.rs` UTC saat çapasını (`sync_from_utc_epoch`) günceller.
- **Ed25519 `.artapp` İmzalama (`pkg_sign.rs`, `shared/src/artapp.rs`):** `section_kind::SIGNATURE (7)` (`pubkey[32] || sig[64]`) ve `ARTAPP_FLAG_SIGNED (1 << 1)`. Hem `scripts/lib/artapp_packer.py` hem `scripts/dotnet/ArtAppPacker.cs` tüm `.artapp` paketlerini derleme sırasında birebir aynı Ed25519 imzasıyla paketler; çekirdek açılışta doğrular ve bozulmuş imzalı paketleri reddeder. Özel geliştirici anahtarları `/Data/System/trusted_keys.cfg` içinde saklanır.

## 3. Kabuk Komutları

- `net` / `dhcp` / `ping <host|ip>`
- `dns <alan_adi>`
- `ntp [sunucu]`
- `curl <http://... | https://...>`
- `crypto <test | sha256 <metin|yol> | verify <paket> | sign <paket> | keys | trust <ad> <hex>>`
- `artapp <list | info <paket>>` (Ed25519 imza güven durumunu gösterir)
