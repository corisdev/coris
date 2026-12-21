#!/bin/sh
# Runs after the .deb or .rpm installs or upgrades Coris. Refreshes the
# launcher's caches so the entry and icon show at once (046 research R6), and
# adds the Coris package repository once per system (054 research R6): the
# marker records that it was added, so an upgrade never brings back a source
# the user removed or switches the channel of one they changed. Uses no
# network and never fails the package operation.
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
fi

marker=/var/lib/coris/repository-added
if [ ! -e "$marker" ]; then
  if [ -f /usr/share/coris/coris.sources ]; then
    template=/usr/share/coris/coris.sources
    source=/etc/apt/sources.list.d/coris.sources
  elif [ -f /usr/share/coris/coris.repo ]; then
    template=/usr/share/coris/coris.repo
    source=/etc/yum.repos.d/coris.repo
  else
    template=
  fi
  if [ -n "$template" ] && [ -d "$(dirname "$source")" ]; then
    if [ ! -e "$source" ]; then
      cp "$template" "$source" && chmod 0644 "$source" || true
    fi
    mkdir -p /var/lib/coris && : > "$marker" || true
  fi
fi
exit 0
