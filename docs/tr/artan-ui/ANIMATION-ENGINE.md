# Faz 7D — Sistem Animasyon Motoru ve Yüksek Kaliteli Duvar Kağıdı Boru Hattı

Faz 7D ile Artan OS'un grafik alt sistemine donanım zamanlayıcısına (`100 Hz` / `10 ms`) kenetli sıfır-kayan-noktalı (**`Q16` sabit noktalı**) bir **Sistem Animasyon Motoru** eklenmiş; aynı zamanda masaüstü duvar kağıdı çözücü ve ölçekleme boru hattı keskinlik ve renk geçişi açısından baştan sona iyileştirilmiştir.

## 1. Duvar Kağıdı ve JPEG Kalite İyileştirmeleri (`jpeg.rs` & `image/mod.rs`)

Masaüstü duvar kağıtlarında gözlemlenen bulanıklık ve ton geçişi basamaklanmasının tüm kaynakları giderilmiştir:

1. **Çift Ölçekleme Kaybının Kaldırılması (`load_from_vfs_cover`):**
   - Önceki akışta `2400x1600` (`3:2`) görseller önce `1080x720` boyutuna küçültülüp ardından `1280x853` boyutuna tekrar büyütülüyordu.
   - Yeni `ImageBuffer::load_from_vfs_cover` görseli tam yerel çözünürlüğünde (`2400x1600`, ara toplayıcı diziler ayırmadan doğrudan `~61 MiB` RAM tasarrufuyla) çözer ve hedef ekran oranına (`16:9` -> `2400x1350`) karşılık gelen merkez bölgeyi **tek geçişte** `1280x720` boyutuna örnekler.
2. **Ortonormal ITU-T T.81 2B IDCT Düzeltmesi (`idct_8x8`):**
   - `1B IDCT` AC taban katsayılarındaki $\sqrt{2}$ çarpanı (`W1..W7`) ve tekil frekans sıralaması (`o0..o3`) düzeltilerek `8x8` blok sınırlarındaki basamaklanma tamamen ortadan kaldırılmıştır.
3. **JFIF `9:3:3:1` Doğrusal Renk (`4:2:0` Chroma) Ara Değerlemesi:**
   - Alt örneklenmiş `Cb/Cr` kanalları `2x2` en yakın komşu kopyalaması yerine JFIF üçgen süzgeciyle (`(9*c00 + 3*c10 + 3*c01 + c11 + 8) >> 4`) pürüzsüzleştirilmiştir.
4. **2-Aşamalı Ayrılabilir Catmull-Rom Bikübik Süzgeç + Alt-LSB Bayer `Q12` Yuvarlama:**
   - `scale_bicubic_crop`, ölçek uyarlamalı Catmull-Rom (`a = -0.5`) kübik çekirdeğini yatay ve dikey eksende `Q12` sabit noktalı aritmetikle uygular; dikey geçiş sonunda `4x4` Bayer alt-bit yuvarlaması uygulayarak düz renklerde sıfır gürültü, koyu gradyanlarda ise 12-bit algısal pürüzsüzlük sağlar.

---

## 2. Sistem Animasyon Motoru (`kernel/src/ui/animation.rs`)

`x86_64-unknown-none` çekirdek ortamında SSE/FPU kullanmadan `Q16` (`1.0 = 65536`) tam sayı aritmetiğiyle çalışan genel amaçlı *tweening* motoru:

- **6 Parametrik Easing Eğrisi (`Easing`):**
  - `Linear`: Sabit hızlı doğrusal geçiş.
  - `SmoothStep`: Hermite S-eğrisi ($3t^2 - 2t^3$) — odak ve saydamlık geçişleri.
  - `CubicOut`: Hızlı kalkış, yumuşak frenleme ($1 - (1 - t)^3$) — Başlat Menüsü açılışı, tam ekran ve simge durumundan geri dönüş.
  - `CubicIn`: İvmelenen çıkış ($t^3$) — pencere kapanışı ve görev çubuğuna küçülme.
  - `QuartOut`: Yüksek dereceli keskin frenleme ($1 - (1 - t)^4$).
  - `SpringOut`: ~%4.9 doğal yaylanma (*overshoot*) ile yerine oturan yay eğrisi — yeni pencere açılışı.
- **Kesintisiz Yeniden Hedefleme (`retarget`) ve Sıfır Boşta CPU Tüketimi:**
  - Devam eden bir animasyon yarıda kesildiğinde anlık ara konumundan yeni hedefe sıçramasız yönlendirilir; elle pencere sürükleme/boyutlandırma sırasında `snap` ile `0 ms` gecikmeli 1:1 fare takibi korunur.
  - Aktif animasyon varken birleştirici `50 FPS` (`20 ms`) hızında çalışır; tüm animasyonlar bittiği anda `has_active_animations == false` dönerek `PID 0` doğrudan `sti; hlt` uyku moduna iner.

## 3. Masaüstü Animasyon Entegrasyonları

- **Pencere Açılışı (`spawn_window`):** Merkezden `%88 -> %100` boyut + `SpringOut` yaylanması ve buzlu cam saydamlık belirmesi (`28 -> 255`).
- **Pencere Kapanışı (`close_window`):** Yaşam döngüsü (`onSaveState -> onPause -> onClose`) anında tamamlanırken görsel `WindowGhost` kabuğu `%100 -> %86` küçülerek ve saydamlaşarak (`CubicIn`) erir.
- **Görev Çubuğuna Küçülme / Geri Yükleme (`minimize_window` / `focus_window`):** Pencere aktif paneldeki (`Üst`, `Alt` veya `Üst+Alt`) kendi görev çubuğu düğmesinin tam koordinatlarına doğru süzülerek küçülür ve tıklanınca o düğmeden dışarı doğru açılır.
- **Tam Ekran ve Panel Geçişleri:** `□` Tam Ekran/Geri Yükle ve `panel` düzen değişimleri pencereleri yeni `WorkArea` sınırlarına `CubicOut` ile kaydırır.
- **Odak Renk Geçişi (`focus_tween`):** Pencereler arası veya masaüstüne odak geçişlerinde başlık çubuğu gradyanı, kenarlık rengi ve gölge derinliği `SmoothStep` ile yumuşakça harmanlanır.
- **Başlat Menüsü (`start_menu.rs`):** Panel kenarından kayarak ve buzlu cam saydamlığı artarak açılır/kapanır.

## 4. Kabuk Kontrolü (`anim`)

- `anim` (veya `anim status`): Animasyon motoru durumunu ve hız yüzdesini gösterir.
- `anim <on | off | slow | normal | fast>`: Animasyonları açar/kapatır veya oynatma hızını (`%55` sinematik yavaş, `%100` varsayılan, `%175` hızlı) canlı değiştirir.
