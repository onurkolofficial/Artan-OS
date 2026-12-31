# Faz 7F–10: Simgeler, Dock Kipleri, Masaüstü, Diyaloglar ve Kullanıcı Güvenliği

Bu belge **Faz 7F**, **Faz 8**, **Faz 8A**, **Faz 8B**, **Faz 9** ve **Faz 10** ile Artan UI masaüstüne eklenen görsel kimlik, etkileşim ve güvenlik katmanlarını özetler.

## 1. Faz 7F & 8 — Tema Uyumlu Simge Paketi ve Uygulama Simgeleri
- **`kernel/src/ui/icons.rs`:** Aydınlık ve Koyu `ArtanTheme` renklerine otomatik uyum sağlayan 31 sistem simgesi (`IconId`) ve VFS üzerinden önbellekli PNG/JPEG görsel yükleyen `AppIcon` soyutlaması (`AppIcon::Pack` | `AppIcon::Image`).
- **Başlık Çubuğu ve Yüzeyler:** Her pencerenin başlık çubuğunda **en solda (`18x18`)** uygulamanın kendi simgesi çizilir; aynı simge Başlat Menüsü, `Alt+Tab` pencere değiştirici, Dockbar ve Dockbar önizleme kartlarında paylaşılır.

## 2. Faz 8A — Seçilebilir Dockbar Kipleri
- `DockDisplayMode::IconAndTitle` (simge + başlık) ve `DockDisplayMode::IconOnly` (yalnızca kompakt simge).
- `SettingsApp` içinden veya `panel dock <icon|title>` komutuyla değiştirilip `/Data/System/desktop.cfg` içine kalıcı olarak kaydedilir.

## 3. Faz 8B — Masaüstü Kısayolları, Marquee Seçim ve Sağ Tık Menüsü
- **`kernel/src/ui/surface.rs`:** `86x90` ızgara hücreli sürükle-bırak kısayollar (`/Data/Artan/desktop_icons.cfg`), boş alanda fare sürükleyerek çoklu **Marquee seçim dikdörtgeni**, çift tık / `Enter` başlatma ve `Delete` kaldırma.
- **`kernel/src/ui/context_menu.rs`:** `38px` kenarlıklı SVG simgeli buzlu cam sağ tık menüleri, basamaklı alt menüler, SDK bağlam menüsü eklentileri (`libartan::ctx_menu`), yukarı açılan menüler (`open_above_anchor`, Başlatıcı Güç menüsü) ve **devre dışı (`disabled`) öğe desteği** (`ContextMenuItem::with_disabled`; panoda kopyalanmış/kesilmiş dosya yoksa masaüstünde `Yapıştır`/`Kes`/`Kopyala` otomatik devre dışı kalır).

## 4. Faz 9 — Artan UI Modal Diyalog Pencereleri (`Layer 5`)
- **`kernel/src/ui/dialog.rs`:** Birleşik `artan-ui` bileşenleriyle (`Button`, `TextInput`, `Breadcrumb`, `SegmentedControl`, `ColorPicker`) oluşturulan ve Ring 3'e `SYS_DIALOG (53)` ile sunulan `Layer 5` buzlu cam diyalogları:
  - **Bilgi / Onay / Giriş / Parola / Renk Seçici:** Sistem uyarıları, silme onayları, tek satırlı metin/parola girişi ve HSV sistem renk seçici (`dialog <info|confirm|input|open|save>`).
  - **Modern `740×480` Dosya Aç / Farklı Kaydet Diyaloğu:** Sol `Konumlar` ve `Depolama` kenar çubuğu, Geri / Yukarı / Yeni Klasör araç çubuğu, tıklanabilir ve elle düzenlenebilir **`Breadcrumb`**, yukarı açılan dosya türü filtresi.
  - **Dosya / Klasör / Kısayol Özellikler ve POSIX İzinleri Diyaloğu (`dialog_kind::PROPERTIES = 7`):** Üstte **`Genel` | `İzinler`** `SegmentedControl` grup butonları (`Tab` kısayolu), ortak kimlik kartı + canlı oktal mod rozeti, **VFS / Dizin Yolu** kartında tek tıkla panoya kopyalayan **Yolu Kopyala** düğmesi (`"Kopyalandı"` bildirimi), genel ayrıntılar tablosu, hızlı ön ayarlı (`Salt Okunur`, `Standart`, `Çalıştırılabilir` / `Yalnızca Sahip`) etkileşimli 3×3 Sahip/Grup/Diğerleri × Okuma/Yazma/Çalıştır matrisi ve pencereyi kapatmayan **`Uygula` -> `Tamam`** akışı (`fs::chmod` + `fs::sync()` sonrasında buton `Tamam`'a döner).

## 5. Faz 10 & 25A — Kullanıcı Hesapları, `AdminAuthMode`, Çalışma Zamanı İzinleri ve Bildirim Politikası
- **`kernel/src/security.rs`:** `/Data/System/users.cfg` üzerinde tuzlu özyinelemeli parola karması; varsayılan `artan` (parola: `artan`, **Yönetici**) ve `guest` (parolasız, **Standart**) hesapları, `/Artan/Users/<kullanici>` ev dizinleri ve **Sistem Ayarları -> Kullanıcılar** yönetim ekranları.
- **Yapılandırılabilir Yönetici İzni Kipi (`AdminAuthMode` — `Parola` / `Yalnızca Onay`):** Tüm Yönetici (UAC) ve yetki yükselme diyaloglarında geçerlidir; **Sistem Ayarları -> Kullanıcılar -> Yönetici Ayarları** veya `uac` komutuyla değiştirilir.
- **Etkileşimli Çalışma Zamanı İzin Diyalogları (Faz 25A):** Yetki gerektiren işlemler `Layer 5` onayı ister ve kararları `/Data/System/permissions.cfg` içine kaydeder (`perm` komutu).
- **Uygulama Bazlı Bildirim İzni (`kernel/src/ui/notifications.rs`):** `SYS_NOTIFY` ve `notifications::push` katmanlarında uygulanır, `/Data/System/notifications.cfg` içinde saklanır ve **Sistem Ayarları -> Uygulamalar ve Bildirimler** ekranından yönetilir.
- **`kernel/src/ui/lock_screen.rs`:** `Layer 6` buzlu cam Kilit / Kullanıcı Değiştirme ekranı (`lock` komutu veya Başlatıcı Güç menüsü).
- Kabuk komutları: `whoami`, `users`, `su <ad> [parola]`, `sudo [on|off]`, `uac [password|confirm]`, `perm [list|reset]`, `useradd <ad> <admin|user> [parola]`, `passwd <yeni>`, `lock`.
