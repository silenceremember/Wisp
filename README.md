# Wisp
Windows 11 x64 · personal desktop integration

[WinRust](https://github.com/HuhDept/WinRust) desktop and file manager, [Smooth](https://github.com/fursonek/smooth) taskbar, adapted [CuteBorders](https://github.com/keifufu/cute-borders), opt-in tiling and Wisp Mocha. Unofficial build. The desktop changes the current user's Windows shell at next sign-in. No system binaries are removed. No backups are made.

## Build
Install Git for Windows, Python 3.11 or newer, Rust stable and MSVC with the Windows SDK. In your clone run one of the following commands.

- `python rebuild.py --pinned` builds the versions pinned in rebuild.py with your checked-out modifications.
- `python rebuild.py --latest` gets all three main branches, applies the published integration patches and builds the updated packages. Review incoming changes first. Incompatible patches stop the build.

Open the generated EXE under `outputs` and select components. The status chip in Smooth checks for new commits. No downloaded binaries are launched automatically.

Win+I, the taskbar gear and ordinary system settings links share one window. The bar menu opens the Islands group. Editors for calendar feeds, AI accounts, privacy, per-app notifications, tray icons and shortcuts can be reached from the same Smooth page.

The Start button uses four rounded panes tinted with the current accent. The app and installer use the original Wisp symbol and wordmark.

## Window layout and theme
Windows open freely. Only deliberately placed restored windows participate in tiling. Maximized windows occupy the native work area. The 12-pixel gaps are measured using visible DWM bounds. The window manager uses Smooth's smooth-motion crate (MIT or Apache-2.0) and the same speed and style settings as the panel. The default WinRust interface follows Smooth colours. Explicit application themes take priority.

Open the Smooth page of the shared system settings to choose panel opacity, shadow intensity, and linked or independent window shadows. The resources are prepared by brand.py. Select the Dwindle or Master diagram, or use Ctrl Alt Space. Drag a title bar and drop the pointer on the left or right layout at the top of the monitor to join Dwindle or Master. Drop outside the picker to release a tile. Choose a small, medium or large target in Smooth settings. Maximized and fullscreen windows keep native behavior.

## Windows Preferences and accent

Windows Preferences reads 17 visual effects from the current account. Change them individually or choose Full quality, Optimized or Full performance. Opening the page never applies a profile.

The language menu supports arrow keys, Enter and Escape. The Colours tab shows the current Windows palette. Choose a shared preset or a custom colour, or keep following Windows. Separate overrides remain available for the shell, borders, setup and all four Wisp cursor colours. Wisp Original and the four Catppuccin palettes use their authored fills, outlines, spinners and tracks when the accent matches. Other accents use a contrasting fill. The track can be made transparent independently of the pointer. Only Apply to Windows writes the accent to the system profile, which switches off wallpaper-based automatic accent selection.

The four panes of Start use the live Smooth accent with a lightness adjustment where contrast requires it. The Wisp mark has a fixed silhouette, a pearl upper layer and an accent lower layer. The launcher and Smooth share the same Rust renderer. Colour follows the accent without a logo timer. The file icon stays static.

In the installer, Preferences reads the same 17 Windows effects and offers the same three presets. Preview selections and fine-tune individual switches before choosing Apply. Discard changes resets the draft. Applying these settings is independent of installing the shell.

## Wisp Shortcuts

Search WinRust commands, filter modified or disabled bindings and record new combinations. The editor shows conflicting commands before saving. Reset an individual binding to its default or disable it. The existing shortcuts.txt format stays compatible. Smooth hotkeys are managed separately.

CuteBorders and Window Tiling are independent choices. They share one host only while either is enabled. Existing installations keep both until changed. The internal WinRustSmooth directory is retained so updates preserve local preferences. The source for Wisp branding is under src/Wisp/brand. Run export.ps1 there to regenerate the ICO from the original artwork.

## Desktop and reinstall

Choose Desktop in Smooth Alt Tab to minimize application windows. Choose Restore windows to bring that group back. The shell, wallpaper and overlays stay visible.

Reinstall prepares and verifies the currently installed components in a fresh staging directory. It replaces managed files individually without backups and keeps user settings, shortcuts and the active cursor scheme. If a replacement fails, some files may have already changed. The installer checks the running shell before replacement, including an older image still mapped in this session. The layout process restarts immediately. Sign out and back in to load the new taskbar and desktop.

## Components
The two patches are applied to the original Git archives. Full source snapshots and license notices are included in the installer. Smooth and its changes are GPLv3, WinRust is MIT or Apache 2.0, CuteBorders is MIT. Wisp artwork and cursor resources are separate from these software licenses.

[Инструкция на русском](README-0.17.1.txt)
