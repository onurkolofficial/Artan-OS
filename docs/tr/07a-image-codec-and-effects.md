# Artan OS — Faz 7A: Birleşik Görsel Çözücü Paketi ve Artan UI Efekt Motoru

Bu belge, hiçbir harici kütüphane (`crate`) ve kayan nokta (`float`) kullanılmadan saf tam sayılı `#![no_std]` Rust ile sıfırdan geliştirilen **8 formatlı Birleşik Görsel Çözücü Paketini (`kernel/src/ui/image/`)** ve **Yüzey Bazlı Artan UI Efekt Motorunu (`kernel/src/ui/effects.rs`)** açıklar.

## 1. Birleşik Görsel Çözücü ve Ölçekleyici (`kernel/src/ui/image/`)

`ImageBuffer::decode_bounded` ve `AnimatedImage::decode` dosya başlık imzasından (*magic bytes*) formatı otomatik algılar:

- **PNG (`png.rs`):** RFC 1950 Zlib + RFC 1951 DEFLATE (`9-bit` hızlı Huffman tablosu + LZ77), çok parçalı `IDAT`, `PLTE`/`tRNS`, 5 PNG tarama satırı filtresi ve `Gray`, `RGB`, `Indexed`, `Gray+Alpha`, `RGBA`.
- **JPEG (`jpeg.rs`):** ITU-T T.81 **Baseline (`SOF0`)** ve çok taramalı **Progressive (`SOF2`)**, `DQT`/`DHT`/`DRI`/`RST`, sabit noktalı ortonormal 2B IDCT ve `4:4:4`/`4:2:2`/`4:2:0` kroma örnekleme.
- **GIF (`gif.rs`):** `GIF87a` ve `GIF89a`, Global/Local renk tabloları, `2..=12` bit değişken genişlikli LZW (Clear/EOI, KwKwK, ertelenmiş Clear), 4 geçişli geçmeli (*interlaced*) tarama, saydamlık, 4 temizleme kipi (*disposal*), `NETSCAPE2.0` döngü sayısı ve çok kareli `AnimatedImage` birleştirici.
- **WebP (`webp/`):**
  - **Kayıpsız `VP8L` (`vp8l.rs`, RFC 9649):** Basit/normal kanonik Huffman, Meta-Prefix karo grupları, Color Cache (`1..=11` bit), 2B uzamsal mesafe haritalı LZ77 ve 4 ters dönüşüm (*Predictor 0..13, Cross-Color, Subtract Green, Color Indexing + 1/2/4/8-bit paketleme*).
  - **Kayıplı `VP8 ` (`vp8.rs`, `vp8_tables.rs`, RFC 6386):** Boolean aritmetik çözücü, segmentasyon, 4×4 ters Walsh-Hadamard & ters DCT, tüm 16×16 / 8×8 / 10× 4×4 yönlü öngörü modları, normal & basit deblocking döngü filtresi ve sabit nokta BT.601 YUV420→ARGB dönüşümü.
  - **Genişletilmiş `VP8X` (`webp/mod.rs`):** Ham ve `VP8L`-sıkıştırmalı `ALPH` alfa kanalı (4 filtre) ile `ANIM` + `ANMF` animasyonlu WebP birleştirme.
- **BMP (`bmp.rs`):** `BITMAPCOREHEADER`–`BITMAPV5HEADER`, bottom-up/top-down, 1/4/8/16/24/32-bpp, `BI_RGB`, `BI_RLE8`, `BI_RLE4`, `BI_BITFIELDS` / `BI_ALPHABITFIELDS` ve akıllı 32-bpp BGRA/BGRX alfa algılama.
- **ICO / CUR (`ico.rs`):** En yüksek çözünürlük/renk derinliğine sahip girdiyi seçer; gömülü PNG veya DIB + 1-bpp AND maskesini çözer.
- **TGA (`tga.rs`):** Sıkıştırılmamış ve RLE TrueColor (15/16/24/32-bpp), Grayscale ve paletli TGA.
- **PNM (`pnm.rs`):** `P1`–`P6` ASCII ve ikili `.pbm`, `.pgm`, `.ppm`.
- **Pürüzsüz & Bikübik Ölçekleme (`mod.rs`):** Simge küçültmeleri için alfa ağırlıklı alan ortalaması (`scale_smooth`), duvar kağıtları için tek geçişli 2-aşamalı ayrılabilir **Catmull-Rom Bikübik** (`scale_cover` / `load_from_vfs_cover`) ve 4×4 Bayer titreşimli bantlama önleyici.

## 2. Yüzey Bazlı Artan UI Efekt Motoru (`kernel/src/ui/effects.rs`)

- **Bağımsız Yüzey Bulanıklık ve Saydamlık Profilleri:**
  - **Paneller (`panel_blur`, `panel_alpha`)**, **Uygulama Pencereleri (`window_blur`, `window_alpha`)** ve **Başlatıcı / Başlat Menüsü (`launcher_blur`, `launcher_alpha`)** ayrı bulanıklık (`0..16 px`) ve saydamlık (`96..255`) değerleriyle ayarlanabilir ve kullanıcı profiline (`desktop.cfg`) kalıcı olarak kaydedilir.
- **Buzlu Cam Arka Plan Bulanıklığı (`blur_rounded_rect`):**
  - Yatay + dikey ayrılabilir kayan pencereli (*sliding-window*) toplayıcı ile yarıçaptan bağımsız **piksel başına O(1)** karmaşıklıkta ve kare başına sıfır heap tahsisiyle (`Compositor::blur_scratch`) çalışır.
- **Güç Tasarrufu Otomatik Geçersiz Kılması (`PowerProfile::PowerSaver`):**
  - Güç Tasarrufu kipi etkinleştirildiğinde kullanıcının kayıtlı özel değerleri silinmeden sistem genelinde bulanıklık (`0 px`), saydamlık (`255` opak) ve tüm pencere/panel gölgeleri (`draw_soft_shadow`) otomatik devre dışı bırakılır; kip kapatıldığında kayıtlı ayarlar anında geri gelir.
- **Çok Katmanlı Yumuşak Ortam Gölgesi (`draw_soft_shadow`):** Karesel sönümlü yumuşak gölge halkaları ve köşe yuvarlatma (`corner_radius`).

## 3. Masaüstü Entegrasyonu ve Kabuk Komutları

- **Evrensel Görsel Kullanımı:** Duvar kağıtları (`fx wp`), uygulama simgeleri (`AppIcon::Image`), önyükleme logosu ve Dosya Yöneticisi (`[IMG]` etiketi) desteklenen 8 formatın tamamıyla şeffaf biçimde çalışır.
- **`imginfo <yol>`:** Desteklenen tüm görsellerin biçimini, boyutunu, alfa durumunu, çözme süresini ve animasyonlu GIF/WebP dosyalarında kare sayısı + toplam süreyi raporlar.
- **`fx`:** `fx panel|window|launcher blur <0..16>`, `fx panel|window|launcher alpha <96..255>`, `fx shadow <0..16>`, `fx radius <0..16>`, `fx reset` ve `fx wp [yol|default]`.
