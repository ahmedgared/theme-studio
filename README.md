# Theme Studio

A native Windows app that changes the Windows look - light/dark, accent colour, transparency - and
keeps one theme shared with Finish Island, so the island and the system match live.

Slice 1 (this build): light/dark for apps and system, transparency, accent colour, and the shared
file at `%LOCALAPPDATA%\ThemeStudio\theme.json`. Arabic first, RTL. Every refusal states its reason
in Arabic; there are no silent no-ops.

Written in Rust against Win32 and drawn with GDI: no web view, no browser in a window.
