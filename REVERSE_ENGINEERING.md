# Windows File Explorer — Reverse Engineering Notes (REA)

This document summarizes the static reverse-engineering findings collected with REA (`reverse-engineer-anything`) and Ghidra 12.2 on this Windows 11 host, and maps them to our clean-room Rust reimplementation (**Neon Explorer**).

## 1. Inspected Shipped Artifacts & Evidence IDs

| Artifact | Size | SHA-256 (prefix) | REA Evidence ID(s) |
| --- | --- | --- | --- |
| `C:\Windows\explorer.exe` | 3,421,136 B | PE32+ x86-64 | Imports: `ev_0c62cb15d20b77c0...`, Resources: `inspect_pe_resources` |
| `C:\Windows\System32\ExplorerFrame.dll` | 3,383,296 B | `8df139c05c2ba17e...` | Imports: `ev_faa583547ff691bc...`, Exports: `ev_33849045ae0b2171...`, Resources: `ev_097a1b811f0ac65c...` |
| `C:\Windows\System32\Windows.UI.FileExplorer.dll` | 2,027,520 B | `f5071cd4c8817dff...` | Imports: `ev_f1bd05db84ff050b...`, Exports: `ev_8be92de46f8f1366...`, Ghidra Overview: `ev_20cdc8ee7afcb32f...` (9,093 procedures, 2,641 strings), String Inventory: `ev_ae1a8bafaf5e69f7...` & `ev_0990fa97aaec2d26...`, Function Dossiers: `ev_d8ad61a3fe5dc0a2...` (`DllGetActivationFactory`), `ev_ceef4886ec6fa3d6...` (`DllGetClassObject`) |
| `C:\Windows\SystemApps\MicrosoftWindows.Client.FileExp_cw5n1h2txyewy\appxmanifest.xml` | 24,709 B | Package v1000.26100.13.0 | Direct manifest inspection |

> **Limitations (observed vs. inferred):** All findings are from static PE inspection, manifest analysis, and Ghidra auto-analysis without live runtime execution or private PDB symbols (`windows.ui.fileexplorer.pdb` load state unknown). Behavior is reconstructed clean-room in Rust from observed subsystem boundaries and standard Windows shell conventions.

---

## 2. Observed Windows 11 File Explorer Architecture

Windows 11 File Explorer splits its responsibilities across three layers:

1. **Classic Shell Frame & Native OS Integration (`explorer.exe` + `ExplorerFrame.dll`)**
   - Uses `SHELL32.dll` (`ShellExecuteExW`, `SHGetKnownFolderItem`, `SHChangeNotify`, `SHChangeNotifyRegisterThread`, `SHCreateShellItemArrayFromIDLists`), `SHLWAPI.dll` (path manipulation/normalization), `PROPSYS.dll` (property stores & metadata), `cldapi.dll` (`CfGetSyncRootInfoByPath` for cloud sync state), `dwmapi.dll` (`DwmSetWindowAttribute`, `DwmExtendFrameIntoClientArea`), `UxTheme.dll`, and `DUI70.dll` (DirectUI legacy frame).
   - Exports COM entry points (`DllGetClassObject`, `DllCanUnloadNow`, `DllGetVersion`).

2. **Modern UI Controller Layer (`Windows.UI.FileExplorer.dll`)**
   - Exports WinRT/COM factories (`DllGetActivationFactory`, `DllGetClassObject`, `DllCanUnloadNow`).
   - Embedded WIL diagnostic paths reveal the exact modular controller decomposition under `pcshell\shell\windows.ui.fileexplorer\src\`:
     - **Tabs (`Tabs\`)**: `FileExplorerTabsController.cpp`, `FileExplorerTab.cpp`, `TabsViewAdapter.cpp`, `FileExplorerTabUpdatedEventArgs.cpp`, `FileExplorerProgressIndicatorSource.cpp`
     - **Navigation & Search (`ModernNavBar\`)**: `FileExplorerNavigationController.cpp`, `NavBarViewAdapter.cpp`, `FileExplorerSearchController.cpp`, `ShadowFilterStore.cpp`, `ConditionParser.h`, `NavigateCommand.cpp`, `NavigateUpCommand.cpp`, `RefreshCommand.cpp`, `CancelCommand.cpp`
     - **Command Bar (`CommandBar\`)**: `FileExplorerCommandBarController.cpp`, `CommandBarViewAdapter.cpp`, `FileExplorerCommandSource.cpp`, `FileExplorerMenuItem.cpp`, `FileExplorerStorageProviderStatusUISource.cpp`, `CompressToCommand.cpp`, `SendToCommand.cpp`, `ToggleCompactModeCommand.cpp`
     - **Folder View & Selection (`FolderView\`, `FileExplorerView\`)**: `FileExplorerFolderViewController.cpp`, `FolderViewSettings.cpp`, `FileExplorerView.cpp`, `FileExplorerSelectionSource.cpp`, `IconRetriever.cpp`, `GalleryFilterCommand.cpp`, `RibbonFilterCommand.cpp`
     - **Context Menu & Properties**: `ContextMenuPresenter.cpp`, `FileExplorerContextMenuSettings.cpp`, `ModernPropertiesVerbHandler.cpp`
     - **Details Pane (`DetailsPane\`)**: `DetailsPaneViewAdapter.cpp`
     - **Settings & Home**: `FileExplorerGlobalSettings.cpp`, `homefoldersettings.cpp`

3. **WinUI 3 XAML Extension Surface (`MicrosoftWindows.Client.FileExp` / `FileExplorerExtensions.dll` + `FileExplorerManaged.dll`)**
   - Hosts XAML controls for `TabsExtension`, `CommandBarExtension`, `NavigationContentExtension`, `FolderViewExtension` (backed by `TableView`, `TableViewColumn`, `ResizeGripper`, `SortIndicator`), `DetailsPaneExtension`, `ContextMenu`, and `FilePropertySheetPresenter`.

---

## 3. Clean-Room Rust Architecture (`projeneon`)

Our Rust implementation mirrors this clean separation of concerns without COM/WinRT bloat:

| Windows Explorer Subsystem | Rust Module (`src/`) | Design Choices |
| --- | --- | --- |
| `Tabs\` (`FileExplorerTabsController`) | `src/tabs.rs` | Multi-tab state, per-tab Back/Forward travel log, tab duplication, `Ctrl+T` / `Ctrl+W`, middle-click close |
| `ModernNavBar\` (`NavigationController`, `SearchController`, `ConditionParser`) | `src/search.rs`, `src/ui/navbar.rs` | Clickable breadcrumb bar + editable path mode (`Ctrl+L`), instant filter + async recursive search supporting `ext:`, `type:folder/file`, `size:>1MB` query conditions |
| `FolderView\` & `FileExplorerView\` | `src/fs_ops.rs`, `src/ui/folder_view.rs` | Background directory loader, Details table (sortable columns: Name, Modified, Type, Size), Grid/Icons view, Compact Mode toggle, Home dashboard (Quick Access + Drives with storage bars), multi-select (`Click`, `Ctrl+Click`, `Shift+Click`, `Ctrl+A`) |
| `CommandBar\` & `CompressToCommand` | `src/ui/command_bar.rs`, `src/fs_ops.rs` | Selection-aware Fluent command bar: New Folder/File, Cut, Copy, Paste, Rename (`F2`), Compress to ZIP / Extract ZIP, Copy Path, Delete to Recycle Bin / Permanent Delete, Sort menu, View menu, Show Hidden toggle, Details Pane toggle |
| `ContextMenuPresenter` | `src/ui/context_menu.rs` | Right-click menus for items & background with quick actions and "Open in Terminal" |
| `DetailsPane\` & `ModernPropertiesVerbHandler` | `src/ui/details_pane.rs`, `src/ui/dialogs.rs` | Toggleable right-hand Details & Preview pane (live text/code preview, live image preview, file metadata) + Properties modal dialog |
| `SHChangeNotifyRegisterThread` & `ExplorerFrame` | `src/watcher.rs`, `src/shell.rs` | Real-time `notify` filesystem watcher for auto-refresh, native Windows file/folder launching (`opener`), Recycle Bin integration (`trash`), Known Folders (`dirs`), disk enumeration (`sysinfo`) |
| `FileExplorerGlobalSettings` | `src/settings.rs`, `src/ui/theme.rs` | Persistent JSON preferences (Dark/Light Fluent-inspired theme, view mode, compact mode, hidden files, pinned Quick Access folders), crisp custom vector icons + Windows Segoe UI font loading |
