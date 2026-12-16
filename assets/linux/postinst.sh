#!/bin/sh
# Runs after the .deb or .rpm installs or removes Coris (046 research R6):
# refreshes the launcher's caches so the entry and icon show at once. Never
# fails the package operation.
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi
exit 0
