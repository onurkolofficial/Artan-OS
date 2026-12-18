# Artan OS — Phase 7A: Unified Image Codec Suite & Artan UI Effects Engine

This document describes the zero-dependency, pure-integer `#![no_std]` **8-Format Unified Image Codec Suite (`kernel/src/ui/image/`)** and the **Per-Surface Artan UI Effects Engine (`kernel/src/ui/effects.rs`)**.

## 1. Unified Image Codec & Resampler (`kernel/src/ui/image/`)

`ImageBuffer::decode_bounded` and `AnimatedImage::decode` auto-detect container format directly from file magic bytes:

- **PNG (`png.rs`):** RFC 1950 Zlib + RFC 1951 DEFLATE (`9-bit` O(1) Huffman lookup + LZ77), multi-chunk `IDAT`, `PLTE`/`tRNS`, all 5 scanline filters, and `Gray`, `RGB`, `Indexed`, `Gray+Alpha`, `RGBA`.
- **JPEG (`jpeg.rs`):** ITU-T T.81 **Baseline (`SOF0`)** and multi-scan **Progressive (`SOF2`)**, `DQT`/`DHT`/`DRI`/`RST`, ortho-normalized integer 2D IDCT, and `4:4:4`/`4:2:2`/`4:2:0` chroma sampling.
- **GIF (`gif.rs`):** `GIF87a` & `GIF89a`, Global/Local color tables, `2..=12`-bit variable-width LZW (Clear/EOI, KwKwK, deferred Clear), 4-pass interlacing, transparency, all 4 disposal methods, `NETSCAPE2.0` loop count, and multi-frame `AnimatedImage` compositing.
- **WebP (`webp/`):**
  - **Lossless `VP8L` (`vp8l.rs`, RFC 9649):** Simple & normal canonical Huffman trees, Meta-Prefix tile groups, Color Cache (`1..=11` bits), 2D spatial distance LZ77, and all 4 reversible transforms (*Predictor 0..13, Cross-Color, Subtract Green, Color Indexing + 1/2/4/8-bit bundling*).
  - **Lossy `VP8 ` (`vp8.rs`, `vp8_tables.rs`, RFC 6386):** Boolean arithmetic decoder, segmentation, 4×4 inverse Walsh-Hadamard & inverse DCT, all 16×16 / 8×8 / 10× 4×4 intra prediction modes, normal & simple in-loop deblocking filters, and fixed-point BT.601 YUV420→ARGB conversion.
  - **Extended `VP8X` (`webp/mod.rs`):** Raw and `VP8L`-compressed `ALPH` alpha planes (all 4 scanline filters) plus `ANIM` + `ANMF` animated WebP frame compositing.
- **BMP (`bmp.rs`):** `BITMAPCOREHEADER`–`BITMAPV5HEADER`, bottom-up & top-down, 1/4/8/16/24/32-bpp, `BI_RGB`, `BI_RLE8`, `BI_RLE4`, `BI_BITFIELDS` / `BI_ALPHABITFIELDS`, and smart 32-bpp BGRA/BGRX alpha detection.
- **ICO / CUR (`ico.rs`):** Selects the highest-resolution / highest-bpp icon entry and decodes embedded PNG payloads or DIB + 1-bpp AND masks.
- **TGA (`tga.rs`):** Uncompressed & RLE TrueColor (15/16/24/32-bpp), Grayscale, and Color-Mapped TGA.
- **PNM (`pnm.rs`):** `P1`–`P6` ASCII and raw binary `.pbm`, `.pgm`, and `.ppm`.
- **Smooth & Bicubic Scaling (`mod.rs`):** Alpha-weighted area integration (`scale_smooth`) for crisp icons/thumbnails and 2-pass separable **Catmull-Rom Bicubic** cover resampling (`scale_cover` / `load_from_vfs_cover`) with 4×4 Bayer dithering for banding-free wallpapers.

## 2. Per-Surface Artan UI Effects Engine (`kernel/src/ui/effects.rs`)

- **Independent Per-Surface Blur & Opacity:**
  - **Panels (`panel_blur`, `panel_alpha`)**, **Application Windows (`window_blur`, `window_alpha`)**, and **Launcher / Start Menu (`launcher_blur`, `launcher_alpha`)** each have independent blur (`0..16 px`) and opacity (`96..255`) controls persisted per user in `desktop.cfg` and exposed in the Settings **Effects FX** tab.
- **Frosted Backdrop Blur (`blur_rounded_rect`):**
  - Separable horizontal + vertical sliding-window accumulator delivering **`O(1)` per-pixel cost** independent of blur radius with zero per-frame heap allocations (`Compositor::blur_scratch`).
- **Non-Destructive Power Saver Override (`PowerProfile::PowerSaver`):**
  - When Power Saver mode is enabled, backdrop blur (`0 px`), surface translucency (`255` opaque), and all drop shadows (`draw_soft_shadow`) are bypassed system-wide without overwriting the user's saved preferences, restoring cleanly when turned off.
- **Feathered Ambient Drop Shadows (`draw_soft_shadow`):** Concentric quadratic-falloff shadow shells and configurable corner radius (`corner_radius`).

## 3. Desktop Integration & Interactive Commands

- **Universal Image Support:** Wallpapers (`fx wp`), application icons (`AppIcon::Image`), boot branding, and File Manager (`[IMG]` badge) transparently work across all 8 supported formats.
- **`imginfo <path>`:** Reports format, native dimensions, alpha status, decode latency (`ms`), and for animated GIF/WebP files also frame count, total duration, and loop count.
- **`fx`:** `fx panel|window|launcher blur <0..16>`, `fx panel|window|launcher alpha <96..255>`, `fx shadow <0..16>`, `fx radius <0..16>`, `fx reset`, and `fx wp [path|default]`.
