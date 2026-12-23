---
version: 1
slug: "crates-logisim-gui-qml-main-qml"
primary_target: "crates/logisim-gui/qml/Main.qml"
related_targets: []
---

# Surface Brief: Main Workbench (FlatLaf Logisim-evolution Layout)

## Mode
Operate — Digital logic schematic capture and real-time 4-state logic simulator matching upstream Java Logisim-evolution (`Frame.java` + `UnifiedHeaderBar.java`) with crisp Qt 6 vector craft.

## Direction contract
- THESIS: Strict 1:1 fidelity to upstream Java Logisim-evolution's layout and FlatLaf Light/Dark aesthetic, upgraded with live component-rendered icons, clean HiDPI QPainter drafting, and accessible contrast.
- OWN-WORLD: FlatIntelliJ Light default (`#F2F2F2` window, `#E6E9EE` header bar, `#F7F8FA` explorer/inspector, `#FFFFFF` pure drafting sheet, `#777777` dot grid, `#3875D6` selection accent) paired with FlatLaf Dark (`#3C3F41` window, `#303338` header bar, `#35383B` explorer/inspector, `#2B2B2B` canvas, `#787F8C` dot grid, `#4B8BBE` accent).
- STORY: Engineers navigate circuits and libraries via the `Design` / `Simulate` top-left tabs, inspect attributes and register state in `Properties` / `State` tabs above the `ZoomControl` footer, control simulation and circuit switching in the `UnifiedHeaderBar`, pick tools from the top Layout Toolbar, and draft cleanly on an unobstructed dot-grid canvas.
- FIRST VIEWPORT: MenuBar (`File..Help`), `UnifiedHeaderBar` (38px), Left Sidebar (`Design`/`Simulate` + `Properties`/`State` + `ZoomControl`), Right Panel (`LayoutToolbar` + dominant unobstructed dot-grid `SchematicCanvasItem`), and compact 22px Status Bar.
- FORM: Upstream Logisim-evolution FlatLaf Swing Workbench (`seed: none (pinned)`, user-requested 1:1 clone of original Java Logisim-evolution layout with minimal extra panels).
- FINISH: "unreviewed and undocumented is unfinished; this build ends with live X11 Light & Dark screenshot verification and passing workspace tests."
