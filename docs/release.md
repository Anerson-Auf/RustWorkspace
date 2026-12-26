**Windows x64** · Download **RustWorkspace-setup.exe** to install for your account. Choose **RustWorkspace.exe** for a portable copy.

- Fixed a Split View race that could leave active windows behind the workspace after a split, resize or focus change.
- Managed Chromium, Discord and Telegram windows now stay mapped during tab switches where supported. Returning to a tab requests a fresh frame to prevent a black surface.
- Restoring or detaching an inactive tab also releases its temporary visibility mask.

Restart RustWorkspace to apply the update. Add affected windows again using Auto or Managed mode.

Updates require GitHub CLI signed in to an account with access to this private repository. The app retrieves the signature automatically.
