<img src="docs/cover.webp" width="100%" alt="RustWorkspace">

<p align="center">
  <strong>Tabs for Windows apps</strong><br>
  Keep your editor, terminal and chat in one window. Pull a tab out whenever you want it back on the desktop.
</p>

<p align="center">
  <a href="https://github.com/Anerson-Auf/RustWorkspace/releases/latest/download/RustWorkspace-setup.exe"><strong>Download the Windows installer</strong></a>
  &nbsp; · &nbsp; Windows x64 &nbsp; · &nbsp; <a href="https://github.com/Anerson-Auf/RustWorkspace/releases/latest/download/RustWorkspace.exe">Portable EXE</a> &nbsp; · &nbsp; <a href="https://github.com/Anerson-Auf/RustWorkspace/releases">Releases</a>
</p>

## Your first group

Run `RustWorkspace-setup.exe` to install for your Windows account. The installer adds a Start menu shortcut and offers a desktop shortcut. No administrator rights are needed. To remove the app, use **Settings → Apps → Installed apps**. If you prefer the portable version, save `RustWorkspace.exe` in a writable folder.

Click **Add window** and start typing the name of an open app. Pick a window to turn it into a tab. Use **＋** for the next one.

Already dragging a window by its title bar? Hold <kbd>Ctrl</kbd> and drop it on the top bar of RustWorkspace.

| Action | Shortcut |
| --- | --- |
| Add a window | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd> |
| Split right or down | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>→</kbd> / <kbd>↓</kbd> |
| Grow or shrink the active pane | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>+</kbd> / <kbd>−</kbd> |
| Merge all panes | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>M</kbd> |
| Switch tabs in a pane | Scroll over the tabs or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>PgUp</kbd> / <kbd>PgDn</kbd> |
| Reorder | Drag a tab onto another tab |
| Return to desktop | Click ↗, middle-click the tab or drag it outside the window |
| Choose a window | <kbd>↑</kbd> / <kbd>↓</kbd> then <kbd>Enter</kbd> |
| Change mode, refresh, go back | <kbd>Tab</kbd> · <kbd>F5</kbd> · <kbd>Esc</kbd> |
| Settings | Click the gear or press <kbd>Ctrl</kbd> + <kbd>,</kbd> when the top bar has focus |

Close the group to restore all remaining windows. Apps keep running in their own processes, with their own audio and memory usage. Group shortcuts are registered only while the group is active and may be unavailable if another program has claimed them.

**Language** · Open Settings and choose **System**, **English** or **Русский**. System follows the Windows display language and falls back to English. Changes apply immediately. The preference lives in `%LOCALAPPDATA%\RustWorkspace\language.json`.

## Split View

Click **Split right** or **Split down** in the top bar. With multiple tabs, the active tab moves into its own pane. With one tab, choose another window in the picker. Split any pane again to build a custom layout, for example a browser on the left with a terminal above chat on the right.

- Drag a divider to resize. Double-click to balance the two sides or press **Esc** during a drag to cancel. Proportions are kept when you resize the workspace.
- Drag a tab to an edge to split there, to the center to join a group, or onto another tab to reorder. An empty pane collapses automatically.
- Use **＋** in a pane to add a window there. Merge a pane with its neighbor or use **Merge all panes** to return to a single tab bar.

Layouts last for the current session. Each app may enforce its own minimum size.

## How tabs work

Start with **Auto**. If an app has trouble resizing or accepting keyboard input, detach its tab and try a different mode.

| Mode | Behavior |
| --- | --- |
| **Managed** | Keeps the app's top-level window and synchronizes its frame, bounds and visibility. Recommended for browsers, terminals and chat apps. |
| **Embedded** | Uses Win32 `SetParent` to place the app inside a native host. Experimental. Auto only selects it for a few classic window classes with matching DPI awareness. |

Managed mode keeps Chromium and Qt windows mapped during tab switches where Windows allows it. RustWorkspace temporarily masks inactive windows and requests a fresh frame when they return. To recover a blank panel after upgrading, detach the affected app and add it again in **Auto** or **Managed** mode.

Some apps draw their own title bars, open separate dialogs or recreate their windows. Fullscreen behavior and taskbar grouping vary by app. Elevated, protected and system windows may be unavailable.

## Updates

RustWorkspace checks for stable releases at startup and every six hours. Both installed and portable copies download updates in the background using [GitHub CLI](https://cli.github.com/) in its default installation folder. Sign in once with `gh auth login` or download the [latest installer](https://github.com/Anerson-Auf/RustWorkspace/releases/latest) manually.

Open **Settings → Updates** to check manually or see download progress. Choose **Restart now** to return your windows to the desktop and apply the update, or **Tomorrow** to postpone this version for 24 hours. Manual checks bypass that delay.

The app checks the RSA signature over the version and SHA-256 digest before running the update. It keeps a backup until the new shell connects to the window manager. If startup fails, the previous executable is restored. Set `RUSTWORKSPACE_NO_UPDATE=1` to disable automatic checks.

<details>
<summary><strong>Build and test</strong></summary>

Use Rust for x64 MSVC, Visual Studio C++ Build Tools and the Windows SDK. GPUI comes through `gpui-kit` with its `gpui-fast` backend. The app icon is embedded in the Windows executable.

```powershell
cargo build --locked --release -p rustworkspace --bin rustworkspace -j 2
cargo test --locked --release -p rustworkspace --bin rustworkspace -j 2
cargo test --locked -p rustworkspace --test tabs -j 2
cargo test --locked -p rustworkspace --test hosting -j 2 -- --ignored --exact native_round_trip
```

The `tabs` test uses simulated windows and pipe messages. It covers adding, switching, reordering and detaching tabs, including restoration after group closure or a broken pipe.

`native_round_trip` creates four temporary Win32 windows and a shell on a private desktop. It checks that the desktop is not receiving input and disables group shortcuts. It exercises both hosting modes, pane resizing, switching, minimizing and disconnect recovery. The separate `preview` test opens a visible UI on the current desktop.

For the compositor regression test, point `RW_TEST_CHROMIUM` at a standalone Chromium test executable and run `cargo test --locked --release -p rustworkspace --test hosting -j 2 chromium::compositor -- --ignored --exact`. It opens visible test windows on the current desktop, loads a local page in a temporary profile, switches tabs, checks for fresh animation frames and verifies that the window is restored when the host disconnects.

</details>

<details>
<summary><strong>Runtime and releases</strong></summary>

The GPUI shell draws the tab bar and window picker. A second instance of the same executable manages native handles and holds the original window styles and placement. It waits for Win32 events and pipe messages. The app never captures or streams window contents. If the shell disconnects, the helper restores surviving windows. Killing both processes at once bypasses recovery.

Build and test a clean commit on main, then push a matching lightweight `vX.Y.Z` tag. The public repository builds a `windows-candidate` artifact for that tag. Download it into an empty directory outside this checkout. From the tagged commit, run `./scripts/release.ps1 -Candidate <directory> -Publish` in PowerShell 7.4+ with a recent GitHub CLI. The script checks the workflow, tag and commit against GitHub's attestations before signing both files locally with the Windows CNG key `RustWorkspace.update.v1`.

For local packaging, install Inno Setup 6 and use `./scripts/release.ps1 -Binary <path-to-exe>`. Add `-Publish` only for a release. This rebuilds the installer locally, so it will have a different digest. GitHub Actions verifies the separate signatures after publication.

</details>
