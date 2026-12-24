# Backend: Native Rust Image Processing Pipeline

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | `features/compress/` and `features/convert/` (`dto.rs`, `service.rs`) — decoding, sRGB normalization, transforms, codecs, and atomic output writes |

**Related docs**: [Compress Feature](../features/compress.md) · [Convert Feature](../features/convert.md) · [Core Workspace Feature](../features/core-workspace.md) · [Testing Strategy (Golden-Image Tests)](../testing/testing-strategy.md)

---

## Image Processing Pipeline (`features/compress/` & `features/convert/`)

1. **Decode**: Read source via `image` crate (`0.25.10`), natively decoding 7 raster formats (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `GIF`, `ICO`) and normalizing CMYK/16-bit inputs cleanly to 8-bit `RgbaImage` / `RgbImage` in sRGB. AVIF input decoding returns typed `ErrImageDecode` until a native AVIF decoder feature/crate is enabled (AVIF output encoding is supported via pure-Rust `ravif`).
2. **Transform**: Optional proportional downscale (`Lanczos3` filter) if `max_dimension` is set; alpha compositing against user fill color when targeting non-alpha formats (`JPEG`, `BMP`).
3. **Encode**:
   - **JPEG**: `mozjpeg` crate (progressive, chroma subsampling, trellis quantization, no EXIF when strip enabled).
   - **PNG**: `oxipng` optimization pass on lossless PNG buffers.
   - **WebP**: `webp` (`libwebp` wrapper) supporting both lossy quality and lossless modes.
   - **AVIF**: `ravif` encoder with configurable quality/speed trade-off.
   - **ICO**: Multi-resolution `.ico` writer embedding selected sizes (`16, 32, 48, 64, 128, 256px`).
   - **BMP / TIFF / GIF**: Standard `image` encoders (first frame for GIF).
4. **Atomic Write**: Write to `<output>.tmp` then rename to final path honoring conflict policy (`Auto-rename (1)`, `Ask`, or `Overwrite`).

[← Back to PRD Index](../README.md)
