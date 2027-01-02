# UI: Interactions, Keyboard Shortcuts, Accessibility & Copy Guidelines

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Desktop keyboard shortcuts, WCAG AA accessibility standards, and bilingual (`id`/`en`) copywriting & key conventions |

**Related docs**: [Design System](./design-system.md) · [Canvas & Konva Specs](./canvas-konva-specs.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md)

---

## 1. Interaction & Keyboard Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + O` | Any Tool Page | Open native file picker dialog |
| `Ctrl + S` | Any Tool Page (Result Ready) | Export / Save processed output |
| `Ctrl + Enter` | Any Tool Page (Input Loaded) | Start processing job |
| `Esc` | Active Job / Modal | Cancel running job or close modal/drawer |
| `Ctrl + Z` / `Ctrl + Y` (`Ctrl+Shift+Z`) | Erase (`MaskEditor`) & Thumbnail Composer | Undo / Redo stroke, text edit, or inpaint pass |
| `Space + Drag` (or Middle Mouse / `H`) | Preview Slider & Konva Editors (`H` in Thumbnail `Edit`) | Pan zoomed canvas (`Hand` tool locks mask drawing & layer drags) |
| `Mouse Wheel` (or `+` / `-`) | Preview Slider & Konva Editors | Zoom in / out (`25%–400%`) |
| `0` | Preview Slider & Konva Editors | Reset zoom to Fit-to-Screen |
| `[` / `]` | Erase (`MaskEditor`) & Thumbnail `Edit` (Selection Mode) | Decrease / Increase brush size (`5px–200px`) |
| `V` / `B` / `M` / `E` / `H` | Erase (`MaskEditor`: `B`/`E`) & Thumbnail `Edit` | Switch between Select Object (`V`), Brush (`B`), Select Area marquee (`M`), Eraser (`E`), and Hand pan (`H`) modes (`Delete`/`Backspace` removes the selected object in `Select` mode) |
| `Space` / `←` `→` / `T` / `Delete` / `Double-Click` | Thumbnail `Video Edit` (Step 1) | Play/Pause video preview (`Space`), scrub timeline playhead (`←`/`→`, `Shift` for `5s`), capture timeline take (`T` or **double-click timeline track**, max `6`), remove focused take marker (`Delete`/`Backspace` or **double-click take marker line** with `stopPropagation()`) |

---

## 2. Accessibility (WCAG AA)

- **Contrast**: Minimum `4.5:1` text contrast and `3:1` UI component/focus-ring contrast across both Light and Dark themes (verified specifically on pastel tool cards).
- **Keyboard Navigation**: Every interactive control (category tabs, tool cards, sliders, dropzone buttons, modal actions, settings tabs) reachable via `Tab` / `Shift+Tab` with clear `:focus-visible` rings.
- **Screen Reader & Semantics**: Proper `aria-label` on icon-only buttons, `role="progressbar"` with `aria-valuenow` on active jobs and Step 1 YouTube preview downloads, `aria-busy="true"` on the thumbnail canvas during active AI operations, and `aria-live="polite"` announcements for job completion or errors. In `/thumbnail` Step 1 (`Video Edit`), provide a dismissible 3-step onboarding cue (`role="region"`, `localStorage` key `mig_thumbnail_video_edit_tour_dismissed`, `motion-safe` pulse highlights respecting `prefers-reduced-motion`), a keyboard-accessible local video dropzone button, a shared `<video>` preview player with `role="slider"` timeline scrubber (`aria-valuemin`/`aria-valuemax`/`aria-valuenow`/`aria-valuetext`), focusable take lines/markers (`1..=6`) supporting click-to-jump and double-click-to-remove (`stopPropagation()`), `aria-live="polite"` announcements on take capture/removal/`6/6` cap, and an inline `role="alert"` strict **Continue →** gate warning (`aria-disabled="true"` when prerequisites are unmet). In `/thumbnail` `Edit`, expose **`Select`**, **`Brush`**, **`Select Area`**, **`Eraser`**, and **`Hand`** as a labeled `role="group"` with `aria-pressed`, and place **`Remove Selected`** (when an object is selected), **`Delete Object`**, and **`Remove BG`** in an adjacent labeled `role="group"` using `disabled` + `aria-describedby` whenever mask coverage is `0` or the required ONNX model is not installed.

---

## 3. Copywriting & Localization Rules (`id` & `en`)

- **Zero Hardcoded UI Strings**: Every visible label, tooltip, `aria-label`, toast, dialog, and error must go through Paraglide message functions (`m.<key>()`).
- **Locale Scope**: `en` (`baseLocale`) and `id` (Bahasa Indonesia). Both locales must maintain 100% key parity (`pnpm check:i18n`).
- **Tone & Voice**:
  - **English (`en`)**: Concise, action-oriented desktop terminology (e.g., *"Remove Background"*, *"Reveal in Explorer"*). Use Title Case for headings, tool names, tab labels, and buttons; use sentence case for helper hints, banners, and error messages.
  - **Bahasa Indonesia (`id`)**: Natural, familiar Indonesian creator/UMKM phrasing — clear and direct, avoiding stiff word-for-word machine translations (e.g., use *"Tampilkan di Explorer"* instead of *"Ungkapkan di Penjelajah"*). Standardize spelling to proper Indonesian (**"Hapus Objek"**, replacing the legacy mixed *"Hapus Object"* in `tool-catalog.ts`).
- **Untranslated Technical Terms (Keep Identical in `en` & `id`)**:
  - Formats & standards: `PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`, `EXIF`, `GPS`, `sRGB`, `CMYK`, `SHA-256`.
  - Hardware & runtime: `DirectML`, `ONNX`, `CPU`, `GPU`, `VRAM`, `RAM`, `x86_64`, `AVX`, `AVX2`, `GGUF`, `llama.cpp`, `ROCm`, `Vulkan`, `CUDA`, `Explorer`, `YouTube`, `yt-dlp`, `FFmpeg`.
  - Model IDs & units: `BiRefNet-lite`, `IS-Net`, `realesr-general-x4v3`, `RealESRGAN_x4plus`, `RealPLKSR`, `MI-GAN`, `LaMa`, `YuNet`, `SmolVLM-500M`, `SmolVLM2-2.2B`, `Qwen3-VL-2B`, `Qwen3-VL-4B`, `FLUX.2-klein-4B`; units `KB`, `MB`, `GB`, `px`, `2x`, `4x`, `6x`, `8x`, `10x`, `1280×720`, `720×1280`, `16:9`, `9:16`; keyboard shortcuts (`Ctrl+O`, `Esc`, etc.).
- **Punctuation & Numeric Formatting**:
  - Use a single ellipsis character (`…`) on active/in-progress labels (*"Processing…"* / *"Memproses…"*).
  - Format live metrics with `tabular-nums` (`4.2 MB → 380 KB (-91%)`, `3 / 20`, `Tile 4 / 16`). Never split a sentence into concatenated fragments across word-order differences (`id` places modifiers after nouns).

---

## 4. Canonical `id` & `en` Copy Glossary (`FR-SET-05`)

Authoritative bilingual terminology used across all routes, shared components, and tests (`M0-FE-01` through `M5-UX-01`).

### 4.1 Navigation & Home Catalog (`home.json` → `home_*`)

| Canonical Key | English (`en`) | Bahasa Indonesia (`id`) | Usage / Notes |
| :--- | :--- | :--- | :--- |
| `home_nav_settings_aria` | Open settings | Buka pengaturan | `Navbar.svelte` icon link `aria-label` |
| `home_nav_settings_tooltip` | Settings | Pengaturan | `Navbar.svelte` tooltip |
| `home_hero_title_prefix` | Every Tool You Need to | Semua Alat Yang Anda Inginkan Untuk | `HomeHero.svelte` main `<h1>` prefix |
| `home_hero_title_highlight` | Edit Images for Free | Mengedit Gambar Secara Gratis | `HomeHero.svelte` gradient highlight |
| `home_hero_subtitle` | Fast, private, offline image editor with high-quality results. | Editor gambar lokal gratis dengan fitur lengkap dan hasil berkualitas tinggi. | `HomeHero.svelte` subtitle |
| `home_category_all` | All | Semua | Category tab |
| `home_category_edit` | Edit | Edit | Category tab |
| `home_category_convert` | Convert | Konversi | Category tab |
| `home_category_create` | Create | Buat | Category tab |
| `home_category_ai` | AI | AI | Category tab |
| `home_tool_compress_title` | Compress Image | Kompres Gambar | `/compress` card & workspace header |
| `home_tool_remove_bg_title` | Remove Background | Hapus Latar Belakang | `/remove-bg` card & workspace header |
| `home_tool_convert_title` | Convert Format | Konversi Format | `/convert` card & workspace header |
| `home_tool_thumbnail_title` | Thumbnail Generator | Thumbnail Generator | `/thumbnail` card & workspace header |
| `home_tool_enhance_title` | Upscale Image | Tingkatkan Gambar | `/enhance` card & workspace header |
| `home_tool_erase_title` | Erase Object | Hapus Objek | `/remove-object` (standardizes legacy *"Hapus Object"*) |
| `home_pagination_prev` | Previous | Sebelumnya | `ToolPagination` |
| `home_pagination_next` | Next | Berikutnya | `ToolPagination` |

### 4.2 Shared Workspace, Actions & Standard States (`common.json` → `common_*`)

| Canonical Key | English (`en`) | Bahasa Indonesia (`id`) | Usage / Notes |
| :--- | :--- | :--- | :--- |
| `common_nav_back_home` | Home | Beranda | Zone 1 back link (`← Home`) |
| `common_action_process` | Process | Proses | Primary CTA in `OptionsSidebar` |
| `common_action_export` | Export | Ekspor | Save/export result (`Ctrl+S`) |
| `common_action_save` | Save | Simpan | Settings / dialog confirmation |
| `common_action_cancel` | Cancel | Batal | Cancel active job (`Esc`) or modal |
| `common_action_retry` | Retry | Coba Lagi | Error recovery button |
| `common_action_reset` | Reset | Reset | Restore default options |
| `common_action_close` | Close | Tutup | Close modal/sheet/banner |
| `common_action_options` | Options | Opsi | Narrow-window `< 1024px` Sheet trigger |
| `common_action_reveal_explorer` | Reveal in Explorer | Tampilkan di Explorer | `tauri-plugin-opener` result CTA |
| `common_action_process_another` | Process Another | Proses Gambar Lain | Result-step quick reset |
| `common_dropzone_title` | Drag & drop images here | Tarik & lepas gambar di sini | `Dropzone` empty state heading |
| `common_dropzone_pick_files` | Pick Files | Pilih File | Single/multi file dialog trigger |
| `common_dropzone_pick_folder` | Pick Folder | Pilih Folder | Batch folder picker (`/compress`, `/convert`, `/remove-bg`) |
| `common_dropzone_formats_hint` | Supported formats: {formats} | Format didukung: {formats} | Accepted extension hint |
| `common_dropzone_shortcut_hint` | Or press Ctrl+O to browse | Atau tekan Ctrl+O untuk memilih file | Keyboard hint |
| `common_dropzone_drag_hint` | Drop images to load | Lepaskan gambar untuk memuat | Active OS drag-over dropzone heading |
| `common_dropzone_skipped_warning` | {count} unsupported file(s) skipped | {count} file tidak didukung dilewati | Non-blocking toast when invalid extensions are dropped |
| `common_batch_count` | Batch: {count} | Batch: {count} | Zone 1 batch badge |
| `common_batch_progress` | Item {current} / {total} | Item {current} / {total} | Batch job counter (`tabular-nums`) |
| `common_status_queued` | Queued | Menunggu | Job / batch item badge |
| `common_status_processing` | Processing… | Memproses… | Active job / batch item badge |
| `common_status_cancelling` | Cancelling… | Membatalkan… | Active cancellation transition (`<= 1s`) |
| `common_status_completed` | Completed | Selesai | Finished job / batch item badge |
| `common_status_failed` | Failed | Gagal | Failed item badge |
| `common_status_cancelled` | Cancelled | Dibatalkan | Cancelled job badge |
| `common_output_section_title` | Output Settings | Pengaturan Output | `OptionsSidebar` section heading |
| `common_output_folder_label` | Output Folder | Folder Output | Directory selector label |
| `common_output_folder_same` | Same as source folder | Sama dengan folder asal | Default output directory option |
| `common_output_folder_choose` | Choose folder… | Pilih folder… | Native folder picker button |
| `common_output_suffix_label` | Filename Suffix | Akhiran Nama File | Suffix input (e.g., `_compressed`, `_nobg`) |
| `common_output_conflict_label` | If File Exists | Jika File Sudah Ada | Conflict policy selector |
| `common_output_conflict_rename` | Auto-number (1) | Tambah nomor otomatis (1) | Safe default overwrite protection |
| `common_output_conflict_overwrite` | Overwrite existing | Timpa file lama | Explicit overwrite option |
| `common_viewer_before` | Before | Sebelum | `BeforeAfterSlider` left pill |
| `common_viewer_after` | After | Sesudah | `BeforeAfterSlider` right pill |
| `common_viewer_zoom_in_aria` | Zoom in | Perbesar | Zoom toolbar icon button |
| `common_viewer_zoom_out_aria` | Zoom out | Perkecil | Zoom toolbar icon button |
| `common_viewer_zoom_fit` | Fit | Sesuaikan | Reset zoom to Fit-to-Screen (`0`) |
| `common_viewer_checkerboard_aria` | Toggle checkerboard backdrop | Ubah latar kotak-kotak | Alpha preview backdrop toggle |
| `common_state_loading_elapsed_label` | Elapsed {duration} | Waktu berjalan {duration} | `JobProgress` elapsed timer (`tabular-nums`) |
| `common_state_loading_cancel_hint` | Press Esc to cancel | Tekan Esc untuk membatalkan | `JobProgress` cancel keyboard hint |
| `common_state_model_required_title` | AI Model Required | Model AI Diperlukan | `ModelRequiredBanner` title |
| `common_state_model_required_body` | Download {model} ({size}) once to run this tool 100% offline. | Unduh {model} ({size}) sekali untuk menjalankan fitur ini 100% offline. | `ModelRequiredBanner` description |
| `common_state_model_download_action` | Download Now | Unduh Sekarang | Inline download trigger |
| `common_state_model_settings_action` | Open Model Settings | Buka Pengaturan Model | Deep link to `/settings#models` |
| `common_state_error_title` | Processing Failed | Proses Gagal | `ErrorBanner` / `ErrorCard` heading |
| `common_state_error_code_label` | Error code: {code} | Kode galat: {code} | Diagnostic `AppError.code` tag |
| `common_state_result_batch_summary` | {succeeded} of {total} files completed | {succeeded} dari {total} file selesai | Batch result full-success summary pill |
| `common_state_result_partial_warning` | {succeeded} completed, {failed} failed | {succeeded} selesai, {failed} gagal | Batch partial-failure / cancelled summary pill |
| `common_maintenance_title` | This Feature Is Under Development | Fitur Ini Sedang Dalam Tahap Pengembangan | `/maintenance` gradient display headline (from Paper `Maintanance Page`) |
| `common_maintenance_body` | This tool is temporarily unavailable. Please check back soon for the latest update. | Fitur ini sedang dalam tahap pengembangan. Mohon tunggu pembaruan terbaru dari kami. | `/maintenance` subtitle |
| `common_maintenance_back_action` | Back to Home | Kembali ke Beranda | `/maintenance` return CTA |
| `common_help_fab_aria` | Open help and support | Buka bantuan dan dukungan | `HelpFab.svelte` floating button `aria-label` |
| `common_help_fab_tooltip` | Help & Support | Bantuan & Dukungan | `HelpFab.svelte` hover tooltip |
| `common_help_modal_title` | Report an Issue | Laporkan Masalah | `HelpModal.svelte` `Dialog.Title` |
| `common_help_modal_description` | Describe what happened and our team will look into it. | Jelaskan kendala yang Anda alami agar tim kami dapat memeriksanya. | `HelpModal.svelte` `Dialog.Description` |
| `common_help_email_label` | Email Address | Alamat Email | Email input label |
| `common_help_email_placeholder` | you@example.com | nama@email.com | Email input placeholder |
| `common_help_email_invalid` | Please enter a valid email address. | Masukkan alamat email yang valid. | Inline client-side validation error |
| `common_help_description_label` | Issue Description | Deskripsi Masalah | Textarea label |
| `common_help_description_placeholder` | Tell us what you were doing when the issue occurred… | Ceritakan apa yang sedang Anda lakukan saat masalah terjadi… | Textarea placeholder |
| `common_help_description_required` | Please describe the issue before submitting. | Mohon jelaskan masalah terlebih dahulu sebelum mengirim. | Inline client-side validation error |
| `common_help_screenshot_label` | Screenshot (Optional) | Tangkapan Layar (Opsional) | Optional attachment field label |
| `common_help_screenshot_pick` | Attach Image | Lampirkan Gambar | `@tauri-apps/plugin-dialog` picker button |
| `common_help_screenshot_clear_aria` | Remove attached screenshot | Hapus lampiran tangkapan layar | Clear button `aria-label` |
| `common_help_include_log_label` | Include error log & system info automatically | Sertakan log error & info sistem secara otomatis | Default-checked toggle label |
| `common_help_privacy_note` | Only recent sanitized errors and basic system info are attached. API keys, passwords, and personal files are never sent. | Hanya error terbaru yang sudah disanitasi dan info sistem dasar yang dilampirkan. Kunci API, kata sandi, dan file pribadi tidak pernah dikirim. | Privacy disclaimer under toggle |
| `common_help_submit_action` | Send Report | Kirim Laporan | Submit button label |
| `common_help_submitting_status` | Sending… | Mengirim… | Loading state label |
| `common_help_success_title` | Report Sent | Laporan Terkirim | Success feedback heading |
| `common_help_success_body` | Thank you! Your ticket ID is {ticketId}. | Terima kasih! ID tiket Anda adalah {ticketId}. | Live submission confirmation |
| `common_help_success_mock_note` | Saved in local preview mode (support endpoint not configured). | Disimpan dalam mode pratinjau lokal (endpoint dukungan belum dikonfigurasi). | Mock transport indicator |
| `common_help_error_title` | Could Not Send Report | Gagal Mengirim Laporan | Error feedback heading |

### 4.3 Tool-Specific Terminology (`tools.json` → `tools_*`)

| Tool Scope | Canonical Key | English (`en`) | Bahasa Indonesia (`id`) |
| :--- | :--- | :--- | :--- |
| **Compress** (`/compress`) | `tools_compress_preset_label` | Preset | Preset |
| | `tools_compress_preset_balanced` | Balanced | Seimbang |
| | `tools_compress_preset_max` | Max Compression | Kompresi Maksimal |
| | `tools_compress_preset_lossless` | Lossless | Tanpa Kehilangan Kualitas |
| | `tools_compress_quality_label` | Quality | Kualitas |
| | `tools_compress_strip_exif_label` | Strip EXIF Metadata | Hapus Metadata EXIF |
| | `tools_compress_saved_summary` | Saved {percent}% ({before} → {after}) | Hemat {percent}% ({before} → {after}) |
| | `tools_compress_larger_warning` | Output is larger than the original. Keeping original file is recommended. | Hasil lebih besar dari file asli. Disarankan tetap memakai file asli. |
| **Convert** (`/convert`) | `tools_convert_format_label` | Target Format | Format Target |
| | `tools_convert_fill_color_label` | Transparency Fill Color | Warna Latar Pengganti Transparansi |
| | `tools_convert_alpha_warning` | {format} does not support transparency; transparent areas will use the fill color. | {format} tidak mendukung transparansi; area transparan akan diisi warna latar. |
| | `tools_convert_ico_sizes_label` | Icon Sizes (.ico) | Ukuran Ikon (.ico) |
| | `tools_convert_keep_tree_label` | Keep Folder Structure | Pertahankan Struktur Folder |
| **Remove BG** (`/remove-bg`) | `tools_remove_bg_model_label` | Segmentation Model | Model Segmentasi |
| | `tools_remove_bg_output_label` | Output Background | Latar Output |
| | `tools_remove_bg_mode_transparent` | Transparent | Transparan |
| | `tools_remove_bg_mode_solid` | Solid Color | Warna Solid |
| | `tools_remove_bg_mode_image` | Custom Image | Gambar Kustom |
| | `tools_remove_bg_edge_feather_label` | Edge Feather | Haluskan Tepi |
| **Upscale** (`/enhance`) | `tools_enhance_scale_label` | Upscale Factor | Skala Pembesaran |
| | `tools_enhance_model_label` | Upscale Model | Model Upscale |
| | `tools_enhance_tile_progress` | Tile {current} / {total} | Tile {current} / {total} |
| | `tools_enhance_size_guard_title` | High-Resolution Output Warning | Peringatan Resolusi Sangat Tinggi |
| | `tools_enhance_size_guard_body` | Output will be {width}×{height} px and may take longer or use more memory. Continue? | Hasil akan berukuran {width}×{height} px dan mungkin memakan waktu serta memori lebih besar. Lanjutkan? |
| | `tools_enhance_size_guard_warn_banner` | Large image ({width}×{height} px → {outWidth}×{outHeight} px, ~{tiles} tiles). Processing may take longer. | Gambar berukuran besar ({width}×{height} px → {outWidth}×{outHeight} px, ~{tiles} tile). Proses mungkin memakan waktu lebih lama. |
| | `tools_enhance_size_guard_source_label` | Source | Asli |
| | `tools_enhance_size_guard_output_label` | Estimated Output | Estimasi Output |
| | `tools_enhance_size_guard_tiles_label` | ~{tiles} tiles | ~{tiles} tile |
| | `tools_enhance_size_guard_switch_2x` | Switch to 2x | Ubah ke 2x |
| | `tools_enhance_size_guard_continue` | Continue Anyway | Tetap Lanjutkan |
| **Erase Object** (`/remove-object`) | `tools_erase_toolbar_aria` | Mask editor controls | Kontrol editor masker |
| | `tools_erase_brush_label` | Brush | Kuas |
| | `tools_erase_eraser_label` | Eraser | Penghapus |
| | `tools_erase_brush_size_label` | Brush Size | Ukuran Kuas |
| | `tools_erase_brush_decrease_aria` | Decrease brush size ([) | Kecilkan ukuran kuas ([) |
| | `tools_erase_brush_increase_aria` | Increase brush size (]) | Besarkan ukuran kuas (]) |
| | `tools_erase_undo_aria` | Undo (Ctrl+Z) | Urungkan (Ctrl+Z) |
| | `tools_erase_redo_aria` | Redo (Ctrl+Y) | Ulangi (Ctrl+Y) |
| | `tools_erase_clear_mask_action` | Clear Mask | Hapus Masker |
| | `tools_erase_run_action` | Erase Object | Hapus Objek |
| | `tools_erase_apply_continue_action` | Apply & Continue | Terapkan & Lanjut Edit |
| | `tools_erase_large_mask_hint` | Tip: Switch to LaMa for cleaner results on large masked areas. | Tip: Gunakan model LaMa untuk hasil lebih rapi pada area objek yang besar. |
| **YouTube Thumbnail** (`/thumbnail`) | `tools_thumbnail_page_title` | Thumbnail Generator | Thumbnail Generator |
| | `tools_thumbnail_stepper_aria` | Thumbnail generator steps | Langkah pembuatan thumbnail |
| | `tools_thumbnail_step_url_label` | Video Edit | Edit Video |
| | `tools_thumbnail_step_face_label` | Custom Face | Foto Wajah |
| | `tools_thumbnail_step_instructions_label` | Instructions | Instruksi |
| | `tools_thumbnail_step_analyzing_label` | Analyze | Analisis |
| | `tools_thumbnail_url_label` | YouTube Video URL | URL Video YouTube |
| | `tools_thumbnail_url_placeholder` | Paste a public or unlisted YouTube link… | Tempel tautan YouTube publik atau tidak publik… |
| | `tools_thumbnail_disclaimer_hint` | For your own creator content or permitted use only. Temporary video files are deleted automatically. | Hanya untuk konten kreator sendiri atau penggunaan yang diizinkan. File video sementara dihapus otomatis. |
| | `tools_thumbnail_official_title` | Official Thumbnails | Thumbnail Resmi |
| | `tools_thumbnail_local_video_dropzone_title` | Drag & Drop Local Video or Browse | Seret & Lepas Video Lokal atau Pilih File |
| | `tools_thumbnail_local_video_dropzone_hint` | Supports MP4, MKV, WebM, MOV. Original file is never modified. | Mendukung MP4, MKV, WebM, MOV. File asli tidak akan diubah. |
| | `tools_thumbnail_local_video_invalid_error` | Unsupported or unreadable video file. Use MP4, MKV, WebM, or MOV. | File video tidak didukung atau rusak. Gunakan MP4, MKV, WebM, atau MOV. |
| | `tools_thumbnail_preview_downloading_title` | Downloading video preview (up to 720p)… | Mengunduh pratinjau video (hingga 720p)… |
| | `tools_thumbnail_preview_cancel_action` | Cancel Download | Batalkan Unduhan |
| | `tools_thumbnail_timeline_scrubber_aria` | Video timeline scrubber | Penggeser linimasa video |
| | `tools_thumbnail_timeline_take_action` | Take Frame ({count}/6) | Ambil Frame ({count}/6) |
| | `tools_thumbnail_timeline_takes_aria` | Captured timeline takes | Frame linimasa yang diambil |
| | `tools_thumbnail_timeline_take_jump_aria` | Jump to take {index} at {time} | Lompat ke tangkapan {index} pada {time} |
| | `tools_thumbnail_timeline_take_remove_aria` | Remove take {index} | Hapus tangkapan {index} |
| | `tools_thumbnail_timeline_take_limit_hint` | Maximum 6 takes reached — remove a marker to capture another frame. | Maksimal 6 tangkapan tercapai — hapus satu penanda untuk mengambil frame lain. |
| | `tools_thumbnail_continue_gate_youtube_video` | Fetch & download the YouTube video first, then capture at least 1 frame on the timeline. | Ambil & unduh video YouTube terlebih dahulu, lalu tangkap minimal 1 frame pada linimasa. |
| | `tools_thumbnail_continue_gate_local_video` | Drop or browse a local video first, then capture at least 1 frame on the timeline. | Pilih atau seret video lokal terlebih dahulu, lalu tangkap minimal 1 frame pada linimasa. |
| | `tools_thumbnail_continue_gate_takes` | Capture at least 1 frame on the timeline (double-click the bar or press Take Frame / T) before continuing. | Tangkap minimal 1 frame pada linimasa (klik ganda bilah atau tekan Ambil Frame / T) sebelum melanjutkan. |
| | `tools_thumbnail_tour_title` | Quick Guide | Panduan Singkat |
| | `tools_thumbnail_tour_dismiss_action` | Got it | Mengerti |
| | `tools_thumbnail_face_title` | Add Your Custom Face (Optional) | Tambah Foto Wajah Kustom (Opsional) |
| | `tools_thumbnail_face_hint` | Upload a face photo (JPEG, PNG, WebP) to blend into your thumbnails. | Unggah foto wajah (JPEG, PNG, WebP) untuk dipadukan ke thumbnail. |
| | `tools_thumbnail_instructions_title` | Custom Instructions | Instruksi Kustom |
| | `tools_thumbnail_instructions_placeholder` | Describe desired style, mood, hook, or layout… | Jelaskan gaya, suasana, teks hook, atau tata letak… |
| | `tools_thumbnail_count_label` | How Many Thumbnails? | Berapa Banyak Thumbnail? |
| | `tools_thumbnail_generate_action` | Generate Thumbnail | Buat Thumbnail |
| | `tools_thumbnail_analyzing_title` | Analyzing Your Video | Menganalisis Video Anda |
| | `tools_thumbnail_results_title` | Generated Thumbnails ({count}) | Hasil Thumbnail ({count}) |
| | `tools_thumbnail_save_action` | Save File | Simpan File |
| | `tools_thumbnail_save_all_action` | Save All | Simpan Semua |
| | `tools_thumbnail_start_over_action` | Start Over | Mulai Ulang |
| | `tools_thumbnail_edit_action` | Edit | Edit |
| | `tools_thumbnail_edit_ai_label` | Edit With AI | Edit dengan AI |
| | `tools_thumbnail_edit_ai_action` | Generate AI | Proses AI |
| | `tools_thumbnail_aspect_ratio_label` | Aspect Ratio | Rasio Aspek |
| | `tools_thumbnail_ratio_landscape_label` | 16:9 Landscape | 16:9 Lanskap |
| | `tools_thumbnail_ratio_shorts_label` | 9:16 Shorts | 9:16 Shorts |
| | `tools_thumbnail_template_label` | Composer Template | Template Komposer |
| | `tools_thumbnail_template_classic_hook` | Classic Hook | Hook Klasik |
| | `tools_thumbnail_template_face_reaction` | Face Reaction | Reaksi Wajah |
| | `tools_thumbnail_template_minimal_bold` | Minimal Bold | Minimalis Tegas |
| | `tools_thumbnail_template_split_comparison` | Split Comparison | Perbandingan Belah |
| | `tools_thumbnail_template_reaction_focus` | Reaction & Focus | Reaksi & Fokus |
| | `tools_thumbnail_template_shorts_spotlight` | Shorts Spotlight | Sorotan Shorts |
| | `tools_thumbnail_generate_title_action` | Generate Video Title | Buat Judul Video |
| | `tools_thumbnail_selection_tools_aria` | Selection tools | Alat seleksi |
| | `tools_thumbnail_select_object_label` | Select | Pilih |
| | `tools_thumbnail_delete_selected_action` | Remove Selected | Hapus Terpilih |
| | `tools_thumbnail_brush_label` | Brush | Kuas |
| | `tools_thumbnail_select_area_label` | Select Area | Pilih Area |
| | `tools_thumbnail_eraser_label` | Eraser | Penghapus |
| | `tools_thumbnail_hand_label` | Hand | Geser |
| | `tools_thumbnail_ai_rendering_cursor_status` | AI rendering… | Merender AI… |
| | `tools_thumbnail_edit_ai_selection_ready_hint` | Selected area active — Generate AI will edit inside your selection with FLUX.2-klein-4B. | Area seleksi aktif — Proses AI akan mengedit di dalam seleksi dengan FLUX.2-klein-4B. |
| | `tools_thumbnail_edit_ai_selection_requires_generative_hint` | Region object generation requires FLUX.2-klein-4B + stable-diffusion.cpp in Settings. Without it, Generate AI updates headline and styling via local VLM while keeping your selection. | Pembuatan objek pada area terpilih memerlukan FLUX.2-klein-4B + stable-diffusion.cpp di Pengaturan. Tanpanya, Proses AI memperbarui judul dan gaya via VLM lokal sambil mempertahankan seleksi. |
| | `tools_thumbnail_edit_ai_generative_fallback_notice` | Headline & styling updated via local VLM. Pixel object generation requires FLUX.2-klein-4B + stable-diffusion.cpp—your selection is preserved for Delete Object or Remove BG. | Judul & gaya diperbarui via VLM lokal. Pembuatan objek gambar memerlukan FLUX.2-klein-4B + stable-diffusion.cpp—seleksi Anda dipertahankan untuk Hapus Objek atau Hapus Latar. |
| | `tools_thumbnail_selection_actions_aria` | Selection actions | Aksi seleksi |
| | `tools_thumbnail_delete_object_action` | Delete Object | Hapus Objek |
| | `tools_thumbnail_remove_bg_action` | Remove BG | Hapus Latar |
| | `tools_thumbnail_delete_empty_hint` | Paint over an object with the Brush first to enable Delete Object. | Sapukan Kuas pada objek terlebih dahulu untuk mengaktifkan Hapus Objek. |
| | `tools_thumbnail_model_missing_hint` | Install {model} in Settings to enable this action. | Pasang {model} di Pengaturan untuk mengaktifkan aksi ini. |
| | `tools_thumbnail_cutout_action` | 1-Click Subject Cutout | Potong Subjek (1-Klik) |
| | `tools_thumbnail_export_size_label` | Export Size ({size} / 2 MB max) | Ukuran Ekspor ({size} / maks 2 MB) |
| | `tools_thumbnail_export_over_limit_hint` | Exceeds 2 MB YouTube limit — switch to auto-optimized JPEG to save. | Melebihi batas 2 MB YouTube — gunakan JPEG teroptimasi otomatis untuk menyimpan. |
| | `tools_thumbnail_vlm_fallback_hint` | Local VLM not installed — using fast frame sharpness & face ranking. | VLM lokal belum terpasang — menggunakan penilaian ketajaman & wajah otomatis. |

### 4.4 Settings & Model Manager (`settings.json` → `settings_*`)

| Canonical Key | English (`en`) | Bahasa Indonesia (`id`) | Usage / Notes |
| :--- | :--- | :--- | :--- |
| `settings_page_title` | Settings | Pengaturan | `/settings` header |
| `settings_tab_general` | General | Umum | Tab 1 (`Setting General`) |
| `settings_tab_hardware` | Hardware | Perangkat Keras | Tab 2 (`Setting Hardware`) |
| `settings_tab_runtime` | Runtime | Runtime | Tab 3 (`Setting Runtime`) |
| `settings_tab_model` | Model | Model | Tab 4 (`Setting Model`) |
| `settings_tab_about` | About | Tentang | Tab 5 (`Setting About`) |
| `settings_hardware_cpu_title` | CPU | CPU | Hardware tab CPU card heading |
| `settings_hardware_compatible_badge` | Compatible | Kompatibel | CPU compatibility status badge (`✓ Compatible`) |
| `settings_hardware_incompatible_badge` | Not Compatible | Tidak Kompatibel | Incompatible hardware badge |
| `settings_hardware_cpu_name_label` | Name | Nama | Processor model label |
| `settings_hardware_cpu_arch_label` | Architecture | Arsitektur | CPU architecture & SIMD badges (`x86_64`, `AVX`, `AVX2`) |
| `settings_hardware_memory_title` | Memory Capacity | Kapasitas Memori | Hardware tab memory card heading |
| `settings_hardware_ram_label` | RAM | RAM | Total system memory label |
| `settings_hardware_vram_label` | VRAM | VRAM | Total dedicated GPU memory label |
| `settings_hardware_gpu_title` | GPU | GPU | Hardware tab GPU card heading |
| `settings_hardware_gpu_accel_label` | Hardware Acceleration | Akselerasi Perangkat Keras | GPU acceleration readiness label |
| `settings_runtime_selections_title` | Runtime Selections | Pilihan Runtime | Runtime tab top config section |
| `settings_runtime_active_label` | Active Runtime | Runtime Aktif | Active runtime pack dropdown (e.g., `GGUF` → `ROCm llama.cpp`) |
| `settings_runtime_autoupdate_label` | Auto-update selected Runtime Extension Packs | Perbarui otomatis Paket Ekstensi Runtime terpilih | Auto-update toggle |
| `settings_runtime_channel_label` | Runtime Updates Channel | Saluran Pembaruan Runtime | `Stable` / `Beta` channel selector |
| `settings_runtime_channel_stable` | Stable | Stabil | Stable channel option |
| `settings_runtime_channel_beta` | Beta | Beta | Beta channel option |
| `settings_runtime_check_updates_action` | Check for Updates | Periksa Pembaruan | Manual runtime update check button |
| `settings_runtime_engines_title` | Engines & Frameworks | Mesin & Framework | Third-party runtime catalog heading |
| `settings_runtime_search_placeholder` | Search runtimes… | Cari runtime… | Runtime catalog search input |
| `settings_runtime_filter_compatible` | Compatible only | Hanya yang kompatibel | Compatibility filter toggle |
| `settings_runtime_filter_all` | All types | Semua tipe | Engine type filter dropdown |
| `settings_runtime_status_latest` | Latest version | Versi terbaru | Up-to-date runtime card badge |
| `settings_runtime_status_non_compatible` | Non Compatible | Tidak Kompatibel | Incompatible GPU/CPU runtime card badge |
| `settings_runtime_action_update` | Update | Perbarui | Update installed runtime pack button |
| `settings_runtime_release_notes_label` | Release Notes | Catatan Rilis | Runtime card release notes link/accordion |
| `settings_theme_label` | Theme | Tema | `ThemeSwitcher` label |
| `settings_theme_light` | Light | Terang | Theme option |
| `settings_theme_dark` | Dark | Gelap | Theme option |
| `settings_theme_system` | System | Ikuti Sistem | OS preference option |
| `settings_language_label` | Language | Bahasa | `LanguageSwitcher` label |
| `settings_language_en` | English | English | Keep native language name |
| `settings_language_id` | Bahasa Indonesia | Bahasa Indonesia | Keep native language name |
| `settings_fontsize_label` | Font Size | Ukuran Teks | `data-font-size` control |
| `settings_fontsize_sm` | Small | Kecil | `87.5%` root scale |
| `settings_fontsize_md` | Medium | Sedang | `100%` root scale (default) |
| `settings_fontsize_lg` | Large | Besar | `112.5%` root scale |
| `settings_general_concurrency_label` | Max Concurrent Jobs | Maksimal Tugas Paralel | `1–4` selector |
| `settings_general_clear_cache_action` | Clear Cache & Temp Files | Bersihkan Cache & File Sementara | `clear_cache` trigger |
| `settings_general_update_ytdlp_action` | Update yt-dlp | Perbarui yt-dlp | Sidecar updater trigger |
| `settings_model_tier_label` | Quality Tier | Tingkat Kualitas | Paper `Setting Model` preset selector |
| `settings_model_tier_eco` | Eco | Hemat | Lightweight / low-RAM tier |
| `settings_model_tier_balanced` | Balanced | Seimbang | Recommended default tier |
| `settings_model_tier_ultra` | Ultra High | Ultra Tinggi | Highest quality tier |
| `settings_model_ep_label` | Execution Provider | Mesin Komputasi | Hardware EP selector |
| `settings_model_ep_auto` | Auto | Otomatis | DirectML → CPU auto fallback |
| `settings_model_ep_directml` | DirectML (GPU) | DirectML (GPU) | Windows GPU EP |
| `settings_model_ep_cpu` | CPU Only | CPU Saja | Force CPU fallback |
| `settings_model_storage_label` | Model Storage Directory | Direktori Penyimpanan Model | Canonical `model_storage_dir` display label |
| `settings_model_storage_change_action` | Change Folder | Ubah Folder | Native folder picker button updating `model_storage_dir` |
| `settings_model_catalog_title` | AI Provider & Local Models | Penyedia AI & Model Lokal | Browsable downloadable model list heading |
| `settings_model_import_action` | Import Local Model | Impor Model Lokal | `FR-SET-02` (`P1`) |
| `settings_model_status_not_installed` | Not Installed | Belum Terpasang | `ModelCard` status badge |
| `settings_model_status_downloading` | Downloading ({percent}%) | Mengunduh ({percent}%) | Active download badge |
| `settings_model_status_verifying` | Verifying SHA-256… | Memverifikasi SHA-256… | Checksum check badge |
| `settings_model_status_installed` | Installed | Terpasang | Ready badge |
| `settings_model_status_update` | Update Available | Pembaruan Tersedia | Manifest update badge |
| `settings_model_action_download` | Download | Unduh | Start download |
| `settings_model_action_pause` | Pause | Jeda | Pause resumable download |
| `settings_model_action_resume` | Resume | Lanjutkan | Resume partial download |
| `settings_model_action_delete` | Delete Model | Hapus Model | Reclaim disk space |
| `settings_model_action_set_default` | Set as Default | Jadikan Default | Select active model for feature |
| `settings_model_badge_default` | Active Default | Default Aktif | Active slot indicator |
| `settings_model_in_use_warning` | This model is currently in use by an active job and cannot be deleted. | Model ini sedang dipakai oleh proses aktif dan tidak dapat dihapus. | Edge-case guard (`FR-SET-01`) |
| `settings_model_pagination_summary` | Showing {start}–{end} of {total} models | Menampilkan {start}–{end} dari {total} model | `SettingsModelTab` pagination range summary |
| `settings_model_pagination_aria` | Model catalog pagination | Paginasi katalog model | `SettingsModelTab` pagination `<nav>` aria-label |
| `settings_model_pagination_prev` | Previous | Sebelumnya | `SettingsModelTab` previous page button |
| `settings_model_pagination_next` | Next | Berikutnya | `SettingsModelTab` next page button |
| `settings_model_pagination_prev_aria` | Go to previous page | Ke halaman sebelumnya | Previous page button aria-label |
| `settings_model_pagination_next_aria` | Go to next page | Ke halaman berikutnya | Next page button aria-label |
| `settings_model_recommend_gpu` | Recommended: GPU ({vram}+ GB VRAM) | Disarankan: GPU (VRAM {vram}+ GB) | `ModelCard` GPU VRAM recommendation |
| `settings_model_recommend_cpu` | Recommended: CPU only ({cores}+ cores) | Disarankan: CPU saja ({cores}+ core) | `ModelCard` CPU-only core recommendation |
| `settings_about_version_label` | App Version | Versi Aplikasi | About tab |
| `settings_about_licenses_title` | Third-Party Licenses | Lisensi Pihak Ketiga | Open-source & model licenses viewer |

### 4.5 Backend `AppError` Messages & Recovery Actions (`errors.json` → `errors_*`)

Every Rust `AppError` variant in [Job Queue & Errors](../backend/job-queue-and-errors.md) maps 1:1 to a localized message and recovery CTA in `src/lib/ipc/client.ts`:

| Rust `AppError` Variant | Message Key & Recovery Key | English (`en`) | Bahasa Indonesia (`id`) |
| :--- | :--- | :--- | :--- |
| `ErrImageDecode` | `errors_image_decode_message`<br>`errors_image_decode_recovery` | Unable to open or decode this image file. It may be corrupted or in an unsupported format.<br>**Recovery**: Choose Another Image | Tidak dapat membuka atau membaca file gambar ini. File mungkin rusak atau formatnya tidak didukung.<br>**Recovery**: Pilih Gambar Lain |
| `ErrOutputNotWritable` | `errors_output_not_writable_message`<br>`errors_output_not_writable_recovery` | Cannot save output to the selected folder. Check folder permissions.<br>**Recovery**: Choose Another Folder | Tidak dapat menyimpan hasil ke folder terpilih. Periksa izin akses folder.<br>**Recovery**: Pilih Folder Lain |
| `ErrModelMissing` | `errors_model_missing_message`<br>`errors_model_missing_recovery` | Required AI model ({model}) is not installed yet.<br>**Recovery**: Download Model | Model AI yang diperlukan ({model}) belum terpasang.<br>**Recovery**: Unduh Model |
| `ErrModelChecksum` | `errors_model_checksum_message`<br>`errors_model_checksum_recovery` | Model download failed SHA-256 verification and the corrupted file was removed.<br>**Recovery**: Retry Download | Unduhan model gagal verifikasi SHA-256 dan file rusak telah dihapus.<br>**Recovery**: Unduh Ulang |
| `ErrDiskSpace` | `errors_disk_space_message`<br>`errors_disk_space_recovery` | Not enough free disk space. At least {neededMb} MB is required.<br>**Recovery**: Free Up Space or Change Folder | Ruang penyimpanan tidak mencukupi. Diperlukan minimal {neededMb} MB ruang kosong.<br>**Recovery**: Kosongkan Ruang atau Ganti Folder |
| `ErrGpuExecution` | `errors_gpu_execution_message`<br>`errors_gpu_execution_recovery` | GPU acceleration failed on this device. Switch to Vulkan or CPU mode in Settings → Runtime.<br>**Recovery**: Switch to Vulkan or CPU in Settings → Runtime | Akselerasi GPU gagal pada perangkat ini. Beralih ke mode Vulkan atau CPU di Pengaturan → Runtime.<br>**Recovery**: Beralih ke Vulkan atau CPU di Pengaturan → Runtime |
| `ErrYtUnavailable` | `errors_yt_unavailable_message`<br>`errors_yt_unavailable_recovery` | This YouTube video is unavailable, private, or the URL is invalid.<br>**Recovery**: Check URL & Try Again | Video YouTube ini tidak tersedia, bersifat pribadi, atau URL tidak valid.<br>**Recovery**: Periksa URL & Coba Lagi |
| `ErrNetworkOffline` | `errors_network_offline_message`<br>`errors_network_offline_recovery` | No internet connection detected. Online access is only needed to download models or fetch YouTube videos.<br>**Recovery**: Retry Connection | Koneksi internet tidak terdeteksi. Akses internet hanya diperlukan untuk mengunduh model atau mengambil video YouTube.<br>**Recovery**: Coba Hubungkan Lagi |
| `ErrCancelled` | `errors_cancelled_message`<br>`errors_cancelled_recovery` | Operation was cancelled.<br>**Recovery**: Dismiss | Proses dibatalkan.<br>**Recovery**: Tutup |
| `ErrValidation` | `errors_validation_message`<br>`errors_validation_recovery` | Please check the highlighted fields and try again.<br>**Recovery**: Review Input | Mohon periksa kembali kolom yang diisi lalu coba lagi.<br>**Recovery**: Periksa Input |
| `ErrSupportSubmit` | `errors_support_submit_message`<br>`errors_support_submit_recovery` | Unable to submit your report right now. Please try again later.<br>**Recovery**: Retry | Laporan Anda belum dapat dikirim saat ini. Silakan coba lagi nanti.<br>**Recovery**: Coba Lagi |
| *(Fallback)* | `errors_unknown_message`<br>`errors_unknown_recovery` | An unexpected error occurred. Please try again.<br>**Recovery**: Retry | Terjadi kesalahan tak terduga. Silakan coba lagi.<br>**Recovery**: Coba Lagi |

---

## 5. Paraglide Message Key Naming Guide & Governance

### 5.1 Namespace File-to-Prefix Mapping (Exact Match)

Each namespace prefix **must match its JSON filename** in `languages/{locale}/` to prevent cross-file collisions (Paraglide compiles all `pathPattern` files into a single flat `m.*` module):

| JSON File (`languages/{locale}/`) | Required Key Prefix | Ownership Scope |
| :--- | :--- | :--- |
| `common.json` | `common_` | Shared buttons, dropzone, batch queue, output settings, zoom/slider viewer, standard states, maintenance |
| `home.json` | `home_` | Top navbar, Home hero, category tabs, tool card titles/descriptions, pagination |
| `settings.json` | `settings_` | `/settings` tabs, theme, language, font size, model manager, hardware EP, storage, about/licenses |
| `tools.json` | `tools_` | Tool-specific controls, presets, hints, modals, and disclaimers for all 6 tool routes |
| `errors.json` | `errors_` | 1:1 localized messages and recovery CTAs for Rust `AppError` codes + fallback |

### 5.2 Key Structure & Character Rules

- **Formula**: `<namespace>_<scope>_<element>[_<variant>]`
- **Format**: Lowercase ASCII `snake_case` matching `^[a-z][a-z0-9_]*$` (valid JavaScript export identifier for Paraglide `m.<key>()`).
- **Length**: Prefer 3–4 segments (max 5). Never use dots (`.`), hyphens (`-`), spaces, or `camelCase` in key names.
- **Approved Scope Tokens**:
  - `common`: `nav`, `action`, `dropzone`, `batch`, `status`, `output`, `viewer`, `state`, `maintenance`, `help`
  - `home`: `nav`, `hero`, `category`, `tool`, `pagination`
  - `settings`: `page`, `tab`, `theme`, `language`, `fontsize`, `general`, `hardware`, `runtime`, `model`, `about`
  - `tools`: `compress`, `convert`, `remove_bg`, `enhance`, `erase`, `thumbnail`
  - `errors`: `image_decode`, `output_not_writable`, `model_missing`, `model_checksum`, `disk_space`, `gpu_execution`, `yt_unavailable`, `network_offline`, `cancelled`, `validation`, `support_submit`, `unknown`

### 5.3 Standardized Element Suffixes

| Suffix | Meaning | Example |
| :--- | :--- | :--- |
| `_title` / `_subtitle` | Headings, card titles, modal titles | `settings_page_title`, `home_hero_subtitle` |
| `_label` | Form field, toggle, slider, or tab label | `tools_compress_quality_label` |
| `_body` / `_description` | Multi-word explanatory text | `common_maintenance_body` |
| `_placeholder` | Input placeholder text | `tools_thumbnail_url_placeholder` |
| `_hint` / `_warning` | Non-blocking helper tip or caution copy | `tools_erase_large_mask_hint`, `tools_convert_alpha_warning` |
| `_action` | Clickable button / link CTA | `common_action_reveal_explorer`, `tools_erase_run_action` |
| `_status` / `_badge` | Read-only state pill or indicator | `settings_model_status_installed` |
| `_aria` / `_tooltip` | Screen-reader `aria-label` or hover tooltip | `common_viewer_zoom_in_aria`, `home_nav_settings_tooltip` |
| `_summary` / `_progress` | Dynamic metric or progress readout | `tools_compress_saved_summary`, `tools_enhance_tile_progress` |
| `_message` / `_recovery` | Error explanation and recovery CTA (`errors.json`) | `errors_gpu_execution_message`, `errors_gpu_execution_recovery` |

### 5.4 Placeholders & Interpolation

- Use Inlang Message Format `{paramName}` with `camelCase` parameter names (`{count}`, `{percent}`, `{current}`, `{total}`, `{before}`, `{after}`, `{size}`, `{model}`, `{neededMb}`, `{formats}`, `{width}`, `{height}`).
- Keep parameter names **identical** between `languages/en/*.json` and `languages/id/*.json`; `pnpm check:i18n` will reject mismatched placeholders.
- Always embed variables inside full localized phrases so English and Indonesian word order remain natural.

### 5.5 Static Access Rule (`eslint.paraglide.config.mjs`)

`pnpm lint:i18n` enforces `paraglide/no-dynamic-message-access`. Dynamic property indexing breaks tree-shaking and fails CI:

```ts
// ❌ Forbidden — fails `pnpm lint:i18n`
const msg = m[`errors_${code}_message`]();

// ✅ Required — static `m.*()` lookup inside a typed map or switch
export function mapAppError(err: AppError): { message: string; recovery: string } {
  switch (err.code) {
    case "ErrModelMissing":
      return {
        message: m.errors_model_missing_message({ model: err.details }),
        recovery: m.errors_model_missing_recovery(),
      };
    case "ErrDiskSpace":
      return {
        message: m.errors_disk_space_message({ neededMb: err.details.needed_mb }),
        recovery: m.errors_disk_space_recovery(),
      };
    // ... remaining AppError variants + default errors_unknown_*
  }
}
```

Apply the same static-getter pattern for `toolDefinitions` in `src/lib/components/home/tool-catalog.ts` (e.g., `title: () => m.home_tool_compress_title()` or a `switch (tool.id)` helper) so language switching updates reactively without dynamic key lookup.

### 5.6 Governance & Handoff to `M0-FE-01`

- **Dual-Locale Commit Rule**: Every PR adding, renaming, or removing a key must update **both** `languages/en/<ns>.json` and `languages/id/<ns>.json` in the same change and pass `pnpm check:i18n` + `pnpm lint:i18n`.
- **No Machine-Translate Blind Merge**: `pnpm machine-translate` may only be used as a rough draft; all `id` strings must be reviewed against Section 4 before merge.
- **`M0-FE-01` Scope Handoff**: `M0-FE-01` implements this spec by updating `project.inlang/settings.json` (`locales: ["en", "id"]` + all 5 `pathPattern` files) and seeding `languages/{en,id}/{home,settings,common,tools,errors}.json` using the exact keys in Section 4.
- **Pre-`M0-FE-01` Namespace Decision (Help / CS & Logging)**: Adding `common.json` and `errors.json` to `project.inlang/settings.json` while keeping `locales: ["en", "es"]` until `M0-FE-01` switches `es` → `id` is the locked approach for `M0-FE-06`.

[← Back to PRD Index](../README.md)
