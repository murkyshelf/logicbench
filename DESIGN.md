---
name: Logisim-evolution (Rust / GPUI desktop editor)
description: Dark-first GPUI schematic editor with responsive project and properties panes.
colors:
  focus-light: "#4075B5"
  focus-dark: "#9ED4E0"
  active-tool-dark: "#F1BE78"
  selection-tint: "#CDE2FB"
  selection-tint-dark: "#293E47"
  window-bg-light: "#F2F2F2"
  chrome-bg-light: "#ECEFF2"
  panel-bg-light: "#F8F8F8"
  canvas-bg-light: "#FFFFFF"
  window-bg-dark: "#222529"
  chrome-bg-dark: "#191B1E"
  panel-bg-dark: "#2A2D31"
  canvas-bg-dark: "#101316"
  signal-true: "#00D200"
  signal-false: "#006400"
  signal-unknown: "#2828FF"
  signal-error: "#C00000"
typography:
  title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 600
    lineHeight: 1.3
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.4
  label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 500
    lineHeight: 1.2
  mono:
    fontFamily: "monospace"
    fontSize: "11px"
    fontWeight: 500
    lineHeight: 1.2
rounded:
  xs: "3px"
  sm: "4px"
  pill: "6px"
spacing:
  tight: "2px"
  gutter: "4px"
  dock: "8px"
  dialog: "12px"
---

## Editor layout

- Dark mode is the default. Preferences can switch the window and canvas to light mode.
- The left pane holds circuits, component search, and simulation state. Properties and signals sit beside the schematic at 1180 logical pixels and above. Smaller windows dock them beneath the project tree.
- The header holds project actions, the circuit picker, simulation controls, and zoom. Circuit tabs and component placement sit above the schematic. The drafting strip holds selection, wiring, probing, text, and viewport tools. The footer shows the active tool, instructions, and cursor coordinates.
- The grid distinguishes fine snap points from 50-unit reference marks. At low zoom the reference marks stay visible after the fine points drop away. In dark mode, logic 1 uses `#00E858`, logic 0 uses `#339933`, unknown uses `#4D9EFF`, and errors use `#F45B5B`.
