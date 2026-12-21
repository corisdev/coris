#!/bin/sh
# Runs after the .deb or .rpm removes Coris. Refreshes the launcher's caches
# (046 research R6). When the package is purged (deb) or its last copy is
# removed (rpm), also deletes the Coris source and the marker that
# postinst.sh made (054 research R6). Never fails the package operation.
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi

case "${1:-}" in
  purge | 0)
    rm -f /etc/apt/sources.list.d/coris.sources /etc/yum.repos.d/coris.repo \
      /var/lib/coris/repository-added || true
    rmdir /var/lib/coris 2>/dev/null || true
    ;;
esac
exit 0
