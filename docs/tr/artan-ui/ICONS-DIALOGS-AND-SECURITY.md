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
- **`kernel/src/ui/context_menu.rs`:** Masaüstünde sağ tıkla açılan buzlu cam bağlam menüsü (uygulama açma, tema/yüzen panel geçişi, kısayol sıralama, kilit ve Hakkında diyalogu).

## 4. Faz 9 — Artan UI Modal Diyalog Pencereleri
- **`kernel/src/ui/dialog.rs`:** `Layer 5` üzerinde açılan `MessageBox`, `ConfirmDialog`, `InputDialog` ve disk gezintili `FileDialog` (Aç / Farklı Kaydet).
- Test komutları: `dialog info`, `dialog confirm`, `dialog input`, `dialog open`, `dialog save`.

## 5. Faz 10 — Kullanıcı Hesapları, Yetki Sistemi ve Kilit Ekranı
- **`kernel/src/security.rs`:** `/Data/System/users.cfg` üzerinde tuzlu özyinelemeli parola karması; varsayılan `artan` (parola: `artan`, **Yönetici**) ve `misafir` (parolasız, **Standart**) hesapları + `/Artan/Users/<kullanici>` ev dizinleri.
- **Erişim Denetimi:** Standart kullanıcılar yükseltme olmadan `/Data/System` ve `/System/ui/Themes` altına yazamaz (`sudo on` veya yönetici oturumu gerekir).
- **`kernel/src/ui/lock_screen.rs`:** `Layer 6` buzlu cam Kilit / Kullanıcı Değiştirme ekranı (`lock` komutu, Başlat Menüsü `Kilitle` düğmesi veya masaüstü sağ tık menüsü).
- Kabuk komutları: `whoami`, `users`, `su <ad> [parola]`, `sudo [on|off]`, `useradd <ad> <admin|user> [parola]`, `passwd <yeni>`, `lock`.
