# WinRustSmooth
Windows 11 x64 · personal desktop integration

[WinRust](https://github.com/HuhDept/WinRust) desktop and file manager, [Smooth](https://github.com/fursonek/smooth) taskbar, adapted [CuteBorders](https://github.com/keifufu/cute-borders), automatic tiling and Wisp Mocha. Unofficial build. The desktop changes the current user's Windows shell at next sign-in. No system binaries are removed. No backups are made.

## Build
Install Git for Windows, Python 3.11 or newer, Rust stable and MSVC with the Windows SDK. In your clone run one of the following commands.

- `python rebuild.py --pinned` builds the versions pinned in rebuild.py with your checked-out modifications.
- `python rebuild.py --latest` gets all three main branches, applies the published integration patches and builds the updated packages. Review incoming changes first. Incompatible patches stop the build.

Open the generated EXE under `outputs` and select components. The status chip in Smooth checks for new commits. No downloaded binaries are launched automatically.

## Window layout and theme
Only restored application windows participate in tiling. Maximized windows occupy the native work area. The 12-pixel gaps are measured using visible DWM bounds. The window manager uses Smooth's smooth-motion crate (MIT or Apache-2.0) and the same speed and style settings as the panel. The default WinRust interface follows Smooth colours. Explicit application themes take priority.

Select the Dwindle or Master diagram in Smooth settings, or use Ctrl Alt Space. Drag a title bar onto another tile to swap the windows. A passive tint shows the destination when transparency is enabled. Maximized and fullscreen windows keep native behavior.

## Components
The two patches are applied to the original Git archives. Full source snapshots and license notices are included in the installer. Smooth and its changes are GPLv3, WinRust is MIT or Apache 2.0, CuteBorders is MIT. Cursor resources are separate from these software licenses.

[Инструкция на русском](README-0.10.txt)
