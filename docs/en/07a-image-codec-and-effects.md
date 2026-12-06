# Artan OS — Phase 7A: Image Decoder (PNG / JPEG) & Vitre Effects Engine

This document describes the zero-dependency `#![no_std]` **PNG and Baseline/Progressive JPEG decoders** and the **Artan Vitre Effects Engine (`effects.rs`)** implemented from scratch in **Phase 7A**.

## 1. Unified Image Codec & Resampler (`kernel/src/ui/image/`)

- **PNG Decoder (`png.rs`):**
  - **RFC 1950 Zlib** validation and **RFC 1951 DEFLATE** bitstream decompression (stored blocks, fixed Huffman, dynamic canonical Huffman with `9-bit` O(1) lookup tables, and LZ77 sliding-window back-references).
  - Parses `IHDR`, multi-chunk `IDAT`, `PLTE`, `tRNS`, and `IEND`; reconstructs all 5 PNG row filters (`None`, `Sub`, `Up`, `Average`, `Paeth`) across `Gray`, `RGB`, `Indexed`, `Gray+Alpha`, and `RGBA` color modes.
- **Baseline & Progressive JPEG Decoder (`jpeg.rs`):**
  - **ITU-T T.81** compliant `DQT`, `DHT` (`9-bit` fast Huffman lookup), and `DRI`/`RST0..RST7` restart interval handling.
  - Full support for both single-scan **Baseline (`SOF0`)** and multi-scan **Progressive (`SOF2`)** spectral selection and successive approximation (`DC First/Refine`, `AC First/Refine`, `EOBRUN`, `ZRL`).
  - Separable integer 2D Inverse DCT (**IDCT**), `4:4:4` / `4:2:2` / `4:2:0` chroma upsampling, and strip-based `YCbCr -> RGB` output conversion minimizing peak kernel heap usage.
- **Smooth Scaling (`mod.rs`):**
  - Alpha-weighted area integration (`scale_smooth`) for crisp, halo-free icon/photo downscaling, fixed-point bilinear interpolation for upscaling, and aspect-preserving `scale_cover`.

## 2. Artan Vitre Effects Engine (`kernel/src/ui/effects.rs`)

- **Frosted Backdrop Blur (`blur_rounded_rect`):**
  - Multi-pass separable horizontal + vertical sliding-window accumulator using `16-bit` fixed-point reciprocals for **`O(1)` per-pixel cost** independent of blur radius.
  - Reuses `Compositor::blur_scratch` for **zero per-frame heap allocations** and clips strictly to rounded window corners.
- **Translucency, Gradients & Specular Glass (`GlassStyle`):**
  - Straight-alpha rounded fills (`fill_rounded_rect_alpha`), top-rounded vertical title-bar gradients (`fill_top_rounded_gradient`), and `1px` inner top specular highlights (`stroke_rounded_glass_border`).
- **Feathered Ambient Drop Shadows (`draw_soft_shadow`):**
  - Renders concentric quadratic-falloff shadow shells beneath floating windows.

## 3. Desktop Integration & Interactive Commands

- **Top Bar Brand Icon:** Decodes `/System/ui/Images/artan-icon.png` (`512x512` RGBA PNG) at boot into an anti-aliased `20x20` badge in the top-left **ARTAN VITRE** pill.
- **File Explorer Live Image Inspector:** Clicking any `.png` or `.jpg` file opens a frosted-glass inspector card rendering the decoded thumbnail over an alpha checkerboard alongside resolution and decode latency (`ms`).
- **Shell Commands:**
  - `imginfo <path>`: Decodes and prints format, resolution, alpha channel status, and decode time.
  - `fx`: Inspects or live-tunes Vitre effects (`fx blur <0..16>`, `fx alpha <96..255>`, `fx shadow <0..16>`, `fx radius <0..16>`, `fx wp [path|default]`).
