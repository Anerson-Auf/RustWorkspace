**Windows x64** · Download **RustWorkspace-setup.exe** to install for your account. Choose **RustWorkspace.exe** for a portable copy.

- Fixed a Split View race that could leave active windows behind the workspace after a split, resize or focus change.
- Merging a pane in a nested layout now moves its tabs to a pane that shares the divider.
- Scrolling over a closing pane or dropping onto a closed tab no longer changes another group.
- Closing the destination pane cancels its window picker, including any selection still in transit.
- Refreshing the window picker keeps the same window selected when the order changes. Long lists render only the rows needed for scrolling.
- Managed Chromium, Discord and Telegram windows now stay mapped during tab switches where supported. Returning to a tab requests a fresh frame to prevent a black surface.
- Restoring or detaching an inactive tab also releases its temporary visibility mask.
- Adding a minimized window now opens it at pane size in both hosting modes. It returns to its original state when the group closes.

Restart RustWorkspace to apply the update. Add affected windows again using Auto or Managed mode.

In-app updates use a signed-in GitHub CLI. The app retrieves the signature automatically. You can also download the installer manually.
