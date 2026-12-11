# Safyre Image

A drop-style image editor for Safyre OS. The picture fills its drop. Tools
are glass beads down the left edge, layers are beads down the right, and
the picture bead at the top holds Back to gallery, New (any size), Open,
Add as layer, Paste as new, Save PNG, Export JPEG, Picture size (scale it
or change the canvas), Undo and Redo.

## What it does

- **Pictures in:** open PNG, JPEG, WebP or GIF (first frame), add a file
  as a layer, or paste a picture copied in SafNet or any app. "Open with"
  in Safyre Files works too.
- **Magic wand:** one click takes the whole background around that spot.
  That covers mostly-solid colours (JPEG speckle and gentle shading
  included) and repeating patterns like the fake grey-and-white
  checkerboard many "transparent" PNGs have drawn in. Only what's connected
  to the click is taken, so the whites of a character's eyes stay.
  "Remove background" does it without a click.
- **Select tool** (top of the tools): click a layer to choose it, drag to
  move it, drag its dotted edges to resize, or type its X and Y in pixels.
  A click off a selection lets it go; a double click on text edits it.
- **Selections:** delete them, cut or copy them to their own layer, or
  copy them to the clipboard. The lasso draws a selection by hand.
- **Layers:** add, copy, paste, duplicate, merge down, hide, rename,
  delete, and drag to reorder.
- **Brush and eraser** with size, hardness and opacity. Colors are picked
  on a color wheel with a dark-to-bright strip under it.
- **Recolor:** tint toward a color, keeping the shading, or turn hue,
  saturation and brightness. It works on the selection or the whole layer.
  "Remove tint" takes off the tint being tried or the one just applied.
- **Text** in any installed font (the font list has a search line), size,
  color, bold or italic. "Change text" rewrites a text layer's words; a
  text layer stays editable until it's merged.
- **Transform:** rotate, flip, resize and free-turn a layer or the whole
  picture; crop and canvas size. The layer's edges show as a dotted line:
  drag a corner to resize it keeping its shape, or an edge to stretch it
  that way.
- Clicking a bead whose pill is open closes it. Click any number (brush
  size, X, width…) to type an exact value; Enter uses it, Esc doesn't.
- **Zoom and pan:** the picture can be pushed well past the drop's edges,
  so anything under a bead can be brought to the middle.
- **Saving:** Save PNG keeps see-through parts; Export JPEG lays the
  picture on white. Every picture's layers are also kept by the app, so
  nothing is lost when it closes. The start screen shows them as beads.

Nothing here uses the network.

## Keys

| Key | Does |
|---|---|
| V W L B E T R | Select, Wand, Lasso, Brush, Eraser, Text, Recolor |
| Ctrl+C / X / V | Copy, cut, paste |
| Delete, Backspace | Delete the selection; with nothing selected, the layer |
| Ctrl+J | Cut the selection to a new layer |
| Ctrl+E | Merge down |
| Ctrl+D | Select none |
| Esc | Close an open pill; else select none and put the tool down |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo |
| Ctrl+S / Ctrl+Shift+S | Save PNG |
| Ctrl+O, Ctrl+N | Open, new |
| + − 0 1 | Zoom in, out, fit, 100 % |
| Ctrl+scroll | Zoom at the pointer |
| Scroll, Space+drag, middle-drag | Pan |
| Alt+click | Pick a color from the picture |

## Building

```
cargo build --release
./target/release/safyre-image [FILE | --new | --paste]
```

Licence: MIT.
