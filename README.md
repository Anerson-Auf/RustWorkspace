<img src="docs/cover.webp" width="100%" alt="RustWorkspace">

<p align="center">
  <strong>Tabs for Windows apps</strong><br>
  Keep your editor, terminal and chat in one window. Pull a tab out whenever you want it back on the desktop.
</p>

<p align="center">
  <a href="https://github.com/Anerson-Auf/RustWorkspace/releases/latest/download/RustWorkspace.exe"><strong>Download RustWorkspace.exe</strong></a>
  &nbsp; · &nbsp; Windows x64 &nbsp; · &nbsp; <a href="https://github.com/Anerson-Auf/RustWorkspace/releases">Releases</a>
</p>

## Your first group

Save `RustWorkspace.exe` in a writable folder and run it without administrator privileges. Click **Add window** and start typing the name of an open app. Pick a window to turn it into a tab. Use **＋** for the next one.

Already dragging a window by its title bar? Hold <kbd>Ctrl</kbd> and drop it on the top bar of RustWorkspace.

| Action | Shortcut |
| --- | --- |
| Add a window | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd> |
| Switch tabs | Scroll over the tabs or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>PgUp</kbd> / <kbd>PgDn</kbd> |
| Reorder | Drag a tab onto another tab |
| Return to desktop | Click ↗, middle-click the tab or drag it outside the window |
| Choose a window | <kbd>↑</kbd> / <kbd>↓</kbd> then <kbd>Enter</kbd> |
| Change mode, refresh, go back | <kbd>Tab</kbd> · <kbd>F5</kbd> · <kbd>Esc</kbd> |
| Settings | Click the gear or press <kbd>Ctrl</kbd> + <kbd>,</kbd> when the top bar has focus |

Close the group to restore all remaining windows. Apps keep running in their own processes, with their own audio and memory usage. Group shortcuts are registered only while the group is active and may be unavailable if another program has claimed them.

**Language** · Open Settings and choose **System**, **English** or **Русский**. System follows the Windows display language and falls back to English. Changes apply immediately. The preference lives in `%LOCALAPPDATA%\RustWorkspace\language.json`.

## How tabs work

Start with **Auto**. If an app has trouble resizing or accepting keyboard input, detach its tab and try a different mode.

| Mode | Behavior |
| --- | --- |
| **Managed** | Keeps the app's top-level window and synchronizes its frame, bounds and visibility. Recommended for browsers, terminals and chat apps. |
| **Embedded** | Uses Win32 `SetParent` to place the app inside a native host. Experimental. Auto only selects it for a few classic window classes with matching DPI awareness. |

Some apps draw their own title bars, open separate dialogs or recreate their windows. Fullscreen behavior and taskbar grouping vary by app. Elevated, protected and system windows may be unavailable.

## Updates

At startup RustWorkspace checks the latest stable GitHub release and downloads newer versions in the background. Access to this private repository requires [GitHub CLI](https://cli.github.com/) in its default installation folder and a signed-in account with read access. Run `gh auth login` once or download releases manually.

When the download icon appears, click it to restore your windows and restart. The app verifies an RSA signature covering the version and the SHA-256 digest of the executable. Set `RUSTWORKSPACE_NO_UPDATE=1` to disable startup checks.

<details>
<summary><strong>Build and test</strong></summary>

Use Rust for x64 MSVC, Visual Studio C++ Build Tools and the Windows SDK. GPUI comes through `gpui-kit`. The app icon is embedded in the Windows executable.

```powershell
cargo build --locked --release -p rustworkspace --bin rustworkspace -j 2
cargo test --locked --release -p rustworkspace --bin rustworkspace -j 2
cargo test --locked --release -p rustworkspace --test hosting -j 2 native_round_trip -- --ignored
```

The last test opens temporary Win32 windows on an interactive desktop. It covers both modes, switching tabs, resizing, minimizing and restoring windows when the shell disconnects. Replace `native_round_trip` with `preview` for a UI preview using synthetic window titles.

</details>

<details>
<summary><strong>Runtime and releases</strong></summary>

The GPUI shell draws the tab bar and window picker. A second instance of the same executable manages native handles and holds the original window styles and placement. It waits for Win32 events and pipe messages. The app never captures or streams window contents. If the shell disconnects, the helper restores surviving windows. Killing both processes at once bypasses recovery.

Releases are signed locally in PowerShell 7.4+ with the Windows CNG key `RustWorkspace.update.v1`. Only the public key is checked in. Build and test a clean commit, push a matching lightweight `vX.Y.Z` tag, then run `scripts/release.ps1 -Binary <path-to-exe> -Publish`. GitHub Actions verifies the published binary against the tag and signature.

</details>
