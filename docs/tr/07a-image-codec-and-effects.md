# Artan OS — Faz 7A: Görsel Çözücü (PNG / JPEG) ve Vitre Efekt Motoru

Bu belge, **Faz 7A** kapsamında hiçbir harici kütüphane (`crate`) kullanılmadan `#![no_std]` Rust ile sıfırdan geliştirilen **PNG ve Progressive/Baseline JPEG görsel çözücülerini** ve **Artan Vitre Efekt Motorunu (`effects.rs`)** açıklar.

## 1. Birleşik Görsel Çözücü ve Ölçekleyici (`kernel/src/ui/image/`)

- **PNG Çözücü (`png.rs`):**
  - **RFC 1950 Zlib** başlık doğrulaması ve **RFC 1951 DEFLATE** sıkıştırma açıcı (sıkıştırılmamış bloklar, sabit Huffman, dinamik kanonik Huffman + `9-bit` O(1) hızlı arama tablosu ve LZ77 geri referans penceresi).
  - `IHDR`, çok parçalı `IDAT`, `PLTE`, `tRNS` ve `IEND` yığınları; 5 PNG tarama satırı filtresi (`None`, `Sub`, `Up`, `Average`, `Paeth`) ve `Gray`, `RGB`, `Indexed`, `Gray+Alpha`, `RGBA` renk kipleri.
- **Baseline & Progressive JPEG Çözücü (`jpeg.rs`):**
  - **ITU-T T.81** uyumlu `DQT`, `DHT` (`9-bit` hızlı Huffman tablosu), `DRI`/`RST0..RST7` yeniden başlatma işaretçileri.
  - Hem tek taramalı **Baseline (`SOF0`)** hem çok taramalı **Progressive (`SOF2`)** spektral seçim ve ardışık yaklaşıklama (`DC First/Refine`, `AC First/Refine`, `EOBRUN`, `ZRL`) desteği.
  - Sabit noktalı 2B ayrılabilir Ters Ayrık Kosinüs Dönüşümü (**IDCT**), `4:4:4` / `4:2:2` / `4:2:0` kroma örnekleme ve bellek dostu şerit tabanlı `YCbCr -> RGB` dönüşümü.
- **Pürüzsüz Ölçekleme (`mod.rs`):**
  - Küçültmelerde *alfa ağırlıklı alan ortalaması* (`scale_smooth` — simge kenarlarında kararma/tırtıklanmayı önler), büyütmelerde çift doğrusal (*bilinear*) enterpolasyon ve en-boy oranını koruyan `scale_cover`.

## 2. Artan Vitre Efekt Motoru (`kernel/src/ui/effects.rs`)

- **Buzlu Cam Arka Plan Bulanıklığı (`blur_rounded_rect`):**
  - Yatay + dikey ayrılabilir kayan pencereli (*sliding-window*) toplayıcı ve `16-bit` sabit noktalı çarpan ile yarıçaptan bağımsız **piksel başına O(1)** karmaşıklıkta çalışır.
  - `Compositor` içindeki yeniden kullanılabilir `blur_scratch` tamponu sayesinde kare başına **sıfır dinamik bellek tahsisi** yapar ve yuvarlatılmış pencere köşelerinin dışına taşmaz.
- **Saydamlık, Gradyan ve Cam Yansımaları (`GlassStyle`):**
  - Düz alfa harmanlama (`fill_rounded_rect_alpha`), üst köşeleri yuvarlatılmış dikey başlık çubuğu gradyanları (`fill_top_rounded_gradient`) ve `1px` iç üst cam parlaması (*specular highlight*, `stroke_rounded_glass_border`).
- **Çok Katmanlı Yumuşak Ortam Gölgesi (`draw_soft_shadow`):**
  - Pencerelerin arkasına karesel sönümlü eşmerkezli yarı saydam gölge halkaları çizer.

## 3. Masaüstü Entegrasyonu ve Canlı Komutlar

- **Üst Panel Logosu:** Açılışta `/System/ui/Images/artan-icon.png` (`512x512` RGBA PNG) çözülerek üst sol **ARTAN VITRE** rozetine pürüzsüz `20x20` alfa harmanlamalı simge olarak yerleştirilir.
- **Dosya Gezgini Görsel Önizleme Kartı:** Herhangi bir `.png` veya `.jpg` dosyasına tıklandığında buzlu cam kart üzerinde şeffaflık damalı zeminiyle birlikte canlı küçük resim, çözünürlük ve çözme süresi (`ms`) gösterilir.
- **Kabuk Komutları:**
  - `imginfo <yol>`: Görselin biçimini, boyutunu, alfa kanalını ve çözme süresini raporlar.
  - `fx`: Canlı efekt parametrelerini (`fx blur <0..16>`, `fx alpha <96..255>`, `fx shadow <0..16>`, `fx radius <0..16>`, `fx wp [yol|default]`) anlık olarak değiştirir.
