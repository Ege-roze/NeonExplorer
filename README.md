# Neon Explorer

Lightweight, native Windows 11 tabbed File Explorer written in **pure Rust + Win32 API + `IExplorerBrowser`** — zero OpenGL, zero WebView, zero Electron, zero external runtime dependencies.

Informed by static reverse engineering of Windows File Explorer (`explorer.exe`, `ExplorerFrame.dll`, `Windows.UI.FileExplorer.dll`, and `MicrosoftWindows.Client.FileExp`) — see [REVERSE_ENGINEERING.md](./REVERSE_ENGINEERING.md).

## Highlights

- **Single Standalone `.exe` (~350 KB):** Statically linked CRT (`+crt-static`) with zero external DLL or runtime downloads required on Windows 10/11 (x64).
- **Native Windows 11 Frameless Tabbed Window:** Custom `WM_NCCALCSIZE` / `WM_NCHITTEST` + `DwmSetWindowAttribute` rounded corners, Aero Snap, Per-Monitor DPI v2 scaling, and flicker-free double-buffered GDI chrome.
- **Native `IExplorerBrowser` Per Tab:**
  - Real Windows right-click context menus (WinRAR, 7-Zip, VS Code, Git, Open With, Properties, etc.).
  - Real system file icons, live image/video/PDF thumbnails, and cloud sync badges.
  - Real Windows drag & drop (Desktop, Discord, Chrome, Explorer, folders).
  - Real Windows file operations (Copy/Cut/Paste, Shell Undo `Ctrl+Z`, inline `F2` rename, Recycle Bin, native progress dialog).
  - Native Navigation Pane, Details Pane, Preview Pane, and Windows Search (`search-ms:`).
- **Clean Dark & Light Themes:** Automatically follows Windows Dark/Light mode (`AppsUseLightTheme`) with a 1-click `Light` / `Dark` switcher.
- **Safe OS Integration (Zero System Files Modified):**
  - Launch directly into any folder: `NeonExplorer.exe "C:\Path\To\Folder"`
  - Optional 1-click **`Shell +` / `Shell ✓`** button registers/unregisters *"Open in Neon Explorer"* strictly under per-user `HKCU\Software\Classes\Directory\...` (no admin required, no Windows system files touched).

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+T` | New tab |
| `Ctrl+W` / Middle-click tab | Close tab |
| `Ctrl+L` / `Alt+D` | Focus Address Bar |
| `Ctrl+F` | Focus Search Box |
| `Alt+Left` / `Alt+Right` / Mouse Back & Forward | Back / Forward |
| `Alt+Up` | Go up one folder |
| `F5` | Refresh |
| `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, `Ctrl+Z`, `F2`, `Del`, `Shift+Del` | Native Windows Shell actions |

## Download (No Installation Required)

Download `NeonExplorer-v0.2.0-win64.exe` from the **Releases** page and run it directly — nothing else to install.

## Build from Source

Requires Rust (MSVC toolchain on Windows 10/11):

```powershell
cargo build --release
.\target\release\neon-explorer.exe
```

## License

[MIT](./LICENSE)
