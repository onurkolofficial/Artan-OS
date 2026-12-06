# Phase 7D — System Animation Engine & High-Precision Wallpaper Pipeline

Phase 7D introduces a hardware-timer-synchronized (`100 Hz` / `10 ms`), zero-floating-point (**`Q16` fixed-point**) **System Animation Engine** (`kernel/src/ui/animation.rs`), alongside major precision upgrades to the JPEG decoder and wallpaper resampling pipeline.

## 1. Wallpaper & JPEG Quality Upgrades (`jpeg.rs` & `image/mod.rs`)

Every source of softness and gradient contour stepping on desktop wallpapers has been eliminated:

1. **Single-Pass Native Cover Resampling (`load_from_vfs_cover`):**
   - Previously, `2400x1600` (`3:2`) wallpapers were fit-shrunk to `1080x720` first and then bilinearly upscaled to `1280x853`.
   - `ImageBuffer::load_from_vfs_cover` now decodes full native resolution (`2400x1600`, bypassing intermediate accumulator buffers to save `~61 MiB` of peak heap) and resamples the exact `16:9` center crop (`2400x1350`) directly to `1280x720` in a single pass.
2. **Ortho-Normalized ITU-T T.81 2D IDCT (`idct_8x8`):**
   - Fixed the missing $\sqrt{2}$ scaling on AC basis weights (`W1..W7`) and odd-part row/column ordering (`o0..o3`), completely eliminating `8x8` block-boundary contour steps on smooth gradients.
3. **JFIF `9:3:3:1` Bilinear `4:2:0` Chroma Upsampling:**
   - Replaced nearest-neighbor `2x2` chroma replication with smooth JFIF triangle-filter interpolation (`(9*c00 + 3*c10 + 3*c01 + c11 + 8) >> 4`).
4. **2-Pass Separable Catmull-Rom Bicubic Filter + Sub-LSB Bayer `Q12` Rounding:**
   - `scale_bicubic_crop` applies scale-adaptive Catmull-Rom (`a = -0.5`) filtering in `Q12` fixed-point across X and Y, finishing with `4x4` Bayer sub-LSB `Q12` rounding (`0..4096`) to eliminate 8-bit Mach banding on subtle dark gradients while keeping solid colors 100% noise-free.

---

## 2. System Animation Engine (`kernel/src/ui/animation.rs`)

Pure integer `Q16` (`1.0 = 65536`) tweening framework built for `#![no_std]` kernel execution without SSE/FPU instructions:

- **6 Easing Curves (`Easing`):**
  - `Linear`: Constant-rate interpolation.
  - `SmoothStep`: Hermite S-curve ($3t^2 - 2t^3$) for focus & opacity cross-fades.
  - `CubicOut`: Fast launch, soft deceleration ($1 - (1 - t)^3$) for Start Menu reveal, maximize, and unminimize.
  - `CubicIn`: Accelerating exit ($t^3$) for window close & minimize.
  - `QuartOut`: High-order snappy deceleration ($1 - (1 - t)^4$).
  - `SpringOut`: Tactile ~4.9% damped spring overshoot settling smoothly to `1.0` for newly opened windows.
- **Interruptible Retargeting & Zero Idle CPU:**
  - `ScalarTween` and `RectTween` redirect mid-flight from their instantaneous interpolated state without jumps, while manual window dragging/resizing uses `snap` for 0-frame cursor lock.
  - Active animations drive `50 FPS` (`20 ms`) composition and immediately drop back to `0%` CPU `sti; hlt` sleep once settled.

## 3. Animated Desktop Interactions

- **Window Open (`spawn_window`):** `88% -> 100%` centered `SpringOut` bloom paired with frosted-glass opacity fade-in.
- **Window Close (`close_window`):** Immediate `onSaveState -> onPause -> onClose` teardown paired with a non-blocking `WindowGhost` (`100% -> 86%` `CubicIn` shrink + fade-out).
- **Minimize & Restore to Taskbar Pill:** Windows fly directly into their exact taskbar pill `Rect` on the active Top/Bottom bar when minimized and bloom back out from that pill when restored.
- **Maximize / Restore & Panel Reflow:** Smooth `CubicOut` geometry transitions across `WorkArea` changes.
- **Focus Cross-Fade (`focus_tween`):** Smooth `SmoothStep` interpolation of title-bar gradients, borders, and drop shadows when switching window/desktop focus.
- **Start Menu (`start_menu.rs`):** Panel-anchored vertical slide + frosted-glass opacity transition.

## 4. Shell Control (`anim`)

- `anim` (or `anim status`): Inspects animation engine state and playback speed.
- `anim <on | off | slow | normal | fast>`: Toggles animations or adjusts speed (`55%`, `100%`, `175%`) live.
