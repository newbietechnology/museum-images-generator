# UI: Navigation, Workspace Layout & Standard States

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Information architecture, 3-zone desktop wireframe, and 5 standard UI states |

**Related docs**: [Screen Specs](./screen-specs.md) · [Design System](./design-system.md) · [Core Workspace Feature](../features/core-workspace.md) · [Frontend Components](../frontend/components-inventory.md)

---

## 1. Information Architecture & Navigation Flow

```mermaid
flowchart TD
    HOME["Home Catalog (/) — Category Tabs & 6 Tool Cards"]
    NAV["Top Navbar — Brand Home, Recent History (P1), Theme Quick Toggle, Settings"]
    NAV --> HOME
    NAV --> SET["Settings (/settings)"]

    HOME --> T1["Compress (/compress)"]
    HOME --> T2["Remove BG (/remove-bg)"]
    HOME --> T3["Convert (/convert)"]
    HOME --> T4["Upscale (/enhance)"]
    HOME --> T5["Erase Object (/remove-object)"]
    HOME --> T6["YouTube Thumbnail (/thumbnail)"]

    T2 -. "If Model Missing" .-> SET_MOD["Settings: Models Tab (#models)"]
    T4 -. "If Model Missing" .-> SET_MOD
    T5 -. "If Model Missing" .-> SET_MOD
    T6 -. "If VLM Missing (Optional)" .-> SET_MOD

    SET --> SET_MOD
    SET --> SET_APP["Appearance Tab (Theme)"]
    SET --> SET_LANG["Language Tab (id / en)"]
    SET --> SET_GEN["General & Sidecars Tab"]
    SET --> SET_ABT["About & Licenses Tab"]
```

---

## 2. Shared 3-Zone Tool Workspace Layout

All six tool pages follow a consistent 3-zone desktop layout inside the Tauri window (default/minimum friendly width `>= 1024×700`, scaling cleanly on 1080p/4K displays):

```text
+-----------------------------------------------------------------------------+
| [<- Home]   Tool Title & Mode Badge           [Batch: 12]   [Settings Icon] |
+---------------------------------------------------+-------------------------+
|                                                   | OPTIONS & EXPORT        |
|                                                   | ----------------------- |
|              CENTER VIEWPORT                      | Model / Preset:         |
|   - Empty State: Drag & Drop / Pick Files         |  [ BiRefNet-lite (v) ]  |
|   - Single Mode: Before/After Slider / Konva      |                         |
|   - Batch Mode: Thumbnail Strip + Active Preview  | Tool Controls:          |
|   - Overlay: Progress Bar + [Cancel]              |  [ Sliders / Toggles ]  |
|                                                   |                         |
|  [Zoom -] [100%] [Zoom +] [Fit]                   | Output Settings:        |
|                                                   |  Folder: [Same as src]  |
|                                                   |  Suffix: [_nobg      ]  |
|                                                   |  Conflict: [Auto (1) ]  |
|                                                   |                         |
|                                                   | [   Process / Export  ] |
|                                                   | [ Reveal in Explorer  ] |
+---------------------------------------------------+-------------------------+
```

---

## 3. Standard UI States

1. **Empty State**: Centered dashed dropzone displaying accepted extensions, single/multi/folder picker buttons, and keyboard hint (`Ctrl+O`).
2. **Loading / Progress State**: Non-blocking overlay or status bar inside the viewport showing percentage, current batch item (`3 / 20`) or tile (`Tile 4 / 16`), elapsed time, and an accessible **Cancel** button (`Esc`).
3. **Model Required State (`ModelRequiredBanner`)**: Non-blocking inline card shown when a required `.onnx` model is not yet installed. Displays model name, license, download size, and a 1-click **Download Now** action (or deep link to `/settings#models`).
4. **Error State**: Localized human-readable alert mapping backend `error_code` to actionable recovery buttons (e.g., **Retry**, **Switch to CPU Mode** on DirectML errors, **Choose Another Folder** on permission errors).
5. **Success State**: Displays output summary (output path, size savings if applicable), interactive Before/After comparison, **Reveal in Explorer** (`tauri-plugin-opener`), and **Process Another** quick reset.

[← Back to PRD Index](../README.md)
