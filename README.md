# Photorust

A lightweight photo editor with layers for the desktop, built with Rust.

![Photorust editing a photo of hot air balloons](docs/images/editor.jpg)

## Install

You need [Git](https://git-scm.com/) and [Rust](https://rustup.rs/) 1.85 or newer. Photorust is developed on Linux.

```bash
git clone https://github.com/IamOumarIbrahim/Photorust
cd Photorust
cargo install --path . --locked
photorust
```

## Your first edit

1. Open a picture with `Ctrl+O`, or drag an image file onto the window.
2. Pick a tool on the left. For example, `B` is the brush and `C` is crop.
3. Change the look with the **Image** and **Filter** menus. Undo with `Ctrl+Z`.
4. Save your layers with `Ctrl+S`.
5. Export a finished picture with `Ctrl+Alt+Shift+W`.

## Find any tool

Press `Ctrl+F` and type what you want. Search covers the tools, the main filters and the main menu commands.

![Searching for the blur filters](docs/images/search.jpg)

## More

- [Guide](docs/GUIDE.md): all features, keyboard shortcuts, file locations and use without a window.
- The timelapse export also needs [ffmpeg](https://ffmpeg.org/).

The sample photo is [CC0, from Wikimedia Commons](assets/banner/CREDITS.md).
