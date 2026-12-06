#!/bin/bash
# Alternativa ao Karabiner: Script Command do Raycast. No Raycast: Settings → Extensions →
# Script Commands → Add Directories → esta pasta; depois dê um Hotkey a "Cajado".
#
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title Cajado
# @raycast.mode silent
# Optional parameters:
# @raycast.packageName Herdr
# @raycast.description Launcher do Herdr-APP (abre e fecha)
"$HOME/.local/bin/cajado" >/dev/null 2>&1 &
