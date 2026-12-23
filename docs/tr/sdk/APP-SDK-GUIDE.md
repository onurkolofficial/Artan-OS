# Artan OS Uygulama SDK Rehberi (`sdk/libartan` & `sdk/libartan-ui`)

Sıfır dış bağımlılıklı `#![no_std]` + `alloc` Rust ile Ring 3 Artan OS GUI uygulamaları geliştirme rehberi.

## 1. Çekirdek SDK (`sdk/libartan`)
- `libartan::entry_point!(main_fn)` — `_start`, `SYS_BRK` bellek ayırıcı ve `SYS_REPORT_CRASH` panik yakalayıcı.
- `AppSettings` (`/Data/Apps/{app.id}/settings.cfg`) ve `AppLogger` (`/Data/Logs/{app.id}/log.txt`).
- `.artloc` yerelleştirme (`LocaleCatalog`, `tr_sys`, `tr_sys_fmt`).
- Sistem çağrıları: dosya I/O, SHM, pencere IPC, ağ/TLS, ses/video/görsel, pano/sürükle-bırak, sistem tepsisi (`tray_register`), yerel diyaloglar (`SYS_DIALOG`) ve düşük gecikmeli oyun girdisi (`SYS_INPUT_POLL`).

## 2. Birleşik Artan UI Çerçevesi (`artan-ui/` & `sdk/libartan-ui`)
Tek kaynak **`artan-ui/src/kit/`** bileşenleri hem Ring 0 hem Ring 3 tarafından paylaşılır: `button`, `card`, `tile`, `option_row`, `label`, `layout`, `toggle`, `progressbar`, `tabbar`, `scrollview`, `listview`, `gridview`, `tableview`, `slider`, `colorpicker`, `segmented`, `sidebar`, `textinput`, `textbox`, `textview`, `contextmenu` (`44px`), `dialog`, `modal`, `toast`, `snapflyout`, `imageview`.

> Pencere bulanıklığı ve saydamlığın çalışması için `onRender` içinde `canvas.clear(Color::TRANSPARENT)` kullanın.

Ayrıntılı İngilizce referans için: [`docs/en/sdk/APP-SDK-GUIDE.md`](../../en/sdk/APP-SDK-GUIDE.md).
