# Safyre Image

A drop-style image editor for Safyre OS. The picture fills its drop. Tools
are glass beads down the left edge, layers are beads down the right, and
the picture bead at the top holds New, Open, Add as layer, Paste as new,
Save PNG, Export JPEG, Undo and Redo.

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
- **Selections:** delete them, cut or copy them to their own layer, or
  copy them to the clipboard. The lasso draws a selection by hand.
- **Layers:** add, copy, paste, duplicate, merge down, hide, rename,
  delete, and drag to reorder.
- **Brush and eraser** with size, hardness and opacity.
- **Recolour:** tint toward a colour, keeping the shading, or turn hue,
  saturation and brightness. It works on the selection or the whole layer.
- **Text** in any installed font, size, colour, bold or italic. A text
  layer stays editable until it's merged.
- **Transform:** rotate, flip, resize and free-turn a layer or the whole
  picture; crop and canvas size.
- **Zoom and pan:** the picture can be pushed well past the drop's edges,
  so anything under a bead can be brought to the middle.
- **Saving:** Save PNG keeps see-through parts; Export JPEG lays the
  picture on white. Every picture's layers are also kept by the app, so
  nothing is lost when it closes. The start screen shows them as beads.

Nothing here uses the network.

## Keys

| Key | Does |
|---|---|
| V W L B E T R | Move, Wand, Lasso, Brush, Eraser, Text, Recolour |
| Ctrl+C / X / V | Copy, cut, paste |
| Delete | Delete the selection |
| Ctrl+J | Cut the selection to a new layer |
| Ctrl+E | Merge down |
| Ctrl+D, Esc | Select none |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo |
| Ctrl+S / Ctrl+Shift+S | Save PNG |
| Ctrl+O, Ctrl+N | Open, new |
| + − 0 1 | Zoom in, out, fit, 100 % |
| Ctrl+scroll | Zoom at the pointer |
| Scroll, Space+drag, middle-drag | Pan |
| Alt+click | Pick a colour from the picture |

## Building

```
cargo build --release
./target/release/safyre-image [FILE | --new | --paste]
```

Licence: MIT.
