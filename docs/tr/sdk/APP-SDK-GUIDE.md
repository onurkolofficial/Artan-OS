# Artan OS Uygulama SDK Rehberi (`sdk/libartan` & `sdk/libartan-ui`)

Sıfır dış bağımlılıklı `#![no_std]` + `alloc` Rust ile Ring 3 Artan OS GUI uygulamaları geliştirme rehberi.

## 1. Çekirdek SDK (`sdk/libartan`)
- `libartan::entry_point!(main_fn)` — `_start`, `SYS_BRK` bellek ayırıcı ve `SYS_REPORT_CRASH` panik yakalayıcı.
- `AppSettings` (`/Data/Apps/{app.id}/settings.cfg`) ve `AppLogger` (`/Data/Logs/{app.id}/log.txt`).
- `.artloc` yerelleştirme (`LocaleCatalog`, `tr_sys`, `tr_sys_fmt`).
- **58 Sistem Çağrısı:** Dosya I/O, parçalı erişim ve eşzamansız arka plan işleri (`SYS_FS_OP = 55`: `STAT`, `RENAME`, `READ_RANGE`, `WRITE_CHUNK`, `JOB_SUBMIT`, `JOB_STATUS`, `JOB_CTL`), SHM, pencere IPC, kısmi kirli dikdörtgen SHM sunumu (`SYS_WIN_PRESENT_RECT = 58` / `ArtanWindow::present_rect`) ve CSD (`SYS_WIN_CTL = 48`, `win_flags::CONFIRM_CLOSE` + `onCloseRequest` / `ArtanApp::run_csd_confirm_close` / `signalCloseRequest`), ağ/TLS, 8 formatlı görsel (`SYS_IMAGE_OP = 49`), çok kanallı ses mikseri/duraklat-durdur/kulaklık/mikrofon (`SYS_AUDIO_OP = 47`, `audio_op::{STOP, SET_PAUSE, PLAY_STATE}` / `libartan::{audio_stop, audio_set_paused, audio_play_state}`), video (`SYS_VIDEO_OP = 46`), kamera (`SYS_CAMERA_OP = 56`, `AppCapabilities::CAMERA`), GPS/konum erişimi (`SYS_LOCATION_OP = 57`, `location_get_fix`, `location_status`), pano (`FILE_CUT` dâhil) ve sürükle-bırak, Layer-Shell ve sistem tepsisi (`SYS_SHELL_OP = 52`), yerel diyaloglar (`SYS_DIALOG = 53`, `ArtanWindow::propertiesDialog` dâhil), görev bellek telemetrisi (`list_tasks` 7. `mem_kib` sütunu), tek pencereli derin bağlantı (`onOpenArgs`) ve düşük gecikmeli oyun girdisi (`SYS_INPUT_POLL = 54`).

## 2. Birleşik Artan UI Çerçevesi (`artan-ui/` & `sdk/libartan-ui`)
Tek kaynak **39 modüllü `artan-ui/src/kit/`** bileşenleri hem Ring 0 hem Ring 3 tarafından paylaşılır; Ring 3 `Canvas` (`Canvas::new_with_blur`) açılır menü ve dropdown'lar için `launcher_blur` / `launcher_alpha` uyumlu gerçek 2 geçişli bulanıklık ve Porter-Duff `SRC_OVER` harmanlama uygular:
- **Yerleşim & Gezinme:** `layout`, `card`, `sidebar` (`Card` ve `Docked` SVG tarzı çizgisel simgeler), `subpage`, `scrollview`, `splitpane`, `tabbar` (`44px`), `tabstrip` (kaydırılabilir CSD sekme şeridi), `breadcrumb` (`>` ayırıcılı, tıklanabilir + metin düzenleme).
- **Girdi & Seçim:** `button` (`44px`), `checkbox` (`44px`), `radio` (`44px`), `toggle` (`44px`), `segmented` (`UiState` & `UiContext`), `selectbox` (kaydırılabilir + klavye + buzlu cam bulanıklık), `slider`, `number_input` (buzlu cam sayısal giriş + `-`/`+` adımlayıcı), `colorpicker`, `textinput`, `textbox` (64 seviyeli birleşik Geri Al, `word_wrap`, `Ctrl+Sol/Sağ`, `find_prev`, `case_sensitive`).
- **Metin, Medya & Listeler:** `label`, `textview`, `imageview`, `progressbar`, `spinner`, `stackedbar`, `tile`, `listview` (`44px`), `gridview`, `tableview`, `option_row`, `option_list`.
- **Katmanlar & Geri Bildirim:** `contextmenu` (`38px` kenarlıklı SVG simgeler, basamaklı alt menüler, klavye gezinmesi, devre dışı öğeler, buzlu cam), `dialog`, `modal`, `toast`, `tooltip`, `snapflyout`, `osd` (Layer 5 `Fn+` Ses/Parlaklık).
- **Simgeler, Eklentiler ve Girdi:** `artan-ui/src/icons.rs` içinde **105 semantik `IconId`** (`Rename`, `Edit`, `Location`, `Vpn`, `Headphones`, `Speaker`, `Mic`, `MicOff`, `Camera` dâhil) ve tema uyumlu kenarlıklı **`draw_outline_icon`**; `libartan::ctx_menu` ile Masaüstü/Dosya Yöneticisi sağ tık alt menü eklentisi kaydı; `libartan::capture_set_config` ile Ekran Yakalama format ve klasör yapılandırması; `libartan_ui::{modifiers_mask, shift_held, ctrl_held, alt_held}` ile Ring 0 → Ring 3 canlı klavye değiştirici aktarımı.

> Pencere bulanıklığı ve saydamlığın çalışması için `onRender` içinde `canvas.clear(Color::TRANSPARENT)` kullanın.

## 3. Standart Artan MVC Mimarisi ve Proje Üretici (`scripts/new-app.py`)
- **Birleşik Kimlik ve `ViewTree`:** `artan_ids!`, `ui_id`, `ui_id_indexed` ve `IntoUiId` ile hem `tree.getById("view_id")` hem `tree.getById(id::VIEW_ID)` erişimi; otomatik `Tab`/`Shift+Tab` odak geçişi (`focusNext`/`focusPrev`), z-sıralı `hitTest`, `tooltipAt` ve `AppRouter<R>` gezinme yığını.
- **Hazır Düzen Şablonları (`sdk/libartan-ui/src/mvc.rs`):** `CsdToolbarLayout`, `TabWorkspaceLayout`, `SidebarDetailLayout`, `SplitWorkspaceLayout` ve `slot_id::*`.
- **Hızlı Proje Oluşturma:** `python scripts/new-app.py <ad> --layout csd|tabs|sidebar|split|cli` (veya `.bat`/`.ps1`/`.sh` başlatıcıları) ile sıfır uyarılı, `.artloc` ve simge destekli MVC proje iskeleti oluşturup `scripts/build-app.py` ile paketleyin.

Ayrıntılı rehberler: [`MVC-ARCHITECTURE.md`](MVC-ARCHITECTURE.md) · [`docs/en/sdk/APP-SDK-GUIDE.md`](../../en/sdk/APP-SDK-GUIDE.md) · [`docs/tr/artan-ui/ARTAN-UI-TOOLKIT.md`](../artan-ui/ARTAN-UI-TOOLKIT.md).
