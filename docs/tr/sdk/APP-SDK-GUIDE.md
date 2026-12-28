# Artan OS Uygulama SDK Rehberi (`sdk/libartan` & `sdk/libartan-ui`)

Sıfır dış bağımlılıklı `#![no_std]` + `alloc` Rust ile Ring 3 Artan OS GUI uygulamaları geliştirme rehberi.

## 1. Çekirdek SDK (`sdk/libartan`)
- `libartan::entry_point!(main_fn)` — `_start`, `SYS_BRK` bellek ayırıcı ve `SYS_REPORT_CRASH` panik yakalayıcı.
- `AppSettings` (`/Data/Apps/{app.id}/settings.cfg`) ve `AppLogger` (`/Data/Logs/{app.id}/log.txt`).
- `.artloc` yerelleştirme (`LocaleCatalog`, `tr_sys`, `tr_sys_fmt`).
- **56 Sistem Çağrısı:** Dosya I/O ve parçalı erişim (`SYS_FS_OP = 55`: `STAT`, `RENAME`, `READ_RANGE`, `WRITE_CHUNK`), SHM, pencere IPC ve CSD (`SYS_WIN_CTL = 48`), ağ/TLS, 8 formatlı görsel (`SYS_IMAGE_OP = 49`), çok kanallı ses mikseri/kulaklık/mikrofon (`SYS_AUDIO_OP = 47`), video (`SYS_VIDEO_OP = 46`), kamera (`SYS_CAMERA_OP = 56`, `AppCapabilities::CAMERA`), pano (`FILE_CUT` dâhil) ve sürükle-bırak, Layer-Shell ve sistem tepsisi (`SYS_SHELL_OP = 52`), yerel diyaloglar (`SYS_DIALOG = 53`, `ArtanWindow::propertiesDialog` dâhil), görev bellek telemetrisi (`list_tasks` 7. `mem_kib` sütunu), tek pencereli derin bağlantı (`onOpenArgs`) ve düşük gecikmeli oyun girdisi (`SYS_INPUT_POLL = 54`).

## 2. Birleşik Artan UI Çerçevesi (`artan-ui/` & `sdk/libartan-ui`)
Tek kaynak **34 modüllü `artan-ui/src/kit/`** bileşenleri hem Ring 0 hem Ring 3 tarafından paylaşılır; Ring 3 `Canvas` (`Canvas::new_with_blur`) açılır menü ve dropdown'lar için `launcher_blur` / `launcher_alpha` uyumlu gerçek 2 geçişli bulanıklık ve Porter-Duff `SRC_OVER` harmanlama uygular:
- **Yerleşim & Gezinme:** `layout`, `card`, `sidebar` (`Card` ve `Docked` SVG tarzı çizgisel simgeler), `subpage`, `scrollview`, `tabbar` (`44px`), `breadcrumb` (`>` ayırıcılı, tıklanabilir + metin düzenleme).
- **Girdi & Seçim:** `button` (`44px`), `toggle` (`44px`), `segmented` (`UiState` & `UiContext`), `selectbox` (buzlu cam bulanıklık), `slider`, `colorpicker`, `textinput`, `textbox`.
- **Metin, Medya & Listeler:** `label`, `textview`, `imageview`, `progressbar`, `spinner`, `stackedbar`, `tile`, `listview` (`44px`), `gridview`, `tableview`, `option_row`, `option_list`.
- **Katmanlar & Geri Bildirim:** `contextmenu` (`40px` kenarlıklı SVG simgeler, devre dışı öğeler, buzlu cam), `dialog`, `modal`, `toast`, `tooltip`, `snapflyout`, `osd` (Layer 5 `Fn+` Ses/Parlaklık).
- **Simgeler (`artan-ui/src/icons.rs`):** **98 semantik `IconId`** (`Vpn`, `Headphones`, `Speaker`, `Mic`, `MicOff`, `Camera` dâhil) ve tema uyumlu kenarlıklı **`draw_outline_icon`** çizicisi.

> Pencere bulanıklığı ve saydamlığın çalışması için `onRender` içinde `canvas.clear(Color::TRANSPARENT)` kullanın.

Ayrıntılı İngilizce referans ve kod örnekleri için: [`docs/en/sdk/APP-SDK-GUIDE.md`](../../en/sdk/APP-SDK-GUIDE.md) ve [`docs/tr/artan-ui/ARTAN-UI-TOOLKIT.md`](../artan-ui/ARTAN-UI-TOOLKIT.md).
