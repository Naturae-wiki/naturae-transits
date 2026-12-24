Naturae
=======

Two programs for the planet search of naturae.wiki:

  naturae-app   the desktop app: link this computer, then it searches stars
                while it is open, and reads the wiki
  naturae       the same work and the wiki from a terminal (see `naturae --help`)

Start naturae-app and follow its first screen. Nothing needs installing.

Check the download first: the sum of the archive must be the one on its
line in SHA256SUMS, on the same page as the download. If it is not, do not
open it.
  Windows (PowerShell):  Get-FileHash naturae-transits-windows-x86_64.zip
  Linux:                 sha256sum -c --ignore-missing SHA256SUMS

Windows: the programs are not signed yet. When SmartScreen says it
protected your PC, choose "More info", then "Run anyway" (once for each).
If Smart App Control is on (Windows 11), it can block them with no way
past it for one program: use the command line inside WSL (the Linux
download), or wait for the signed programs.

Linux: the app needs the X11 libraries a desktop already has. On a minimal
system, install them first (Ubuntu and Debian:
`sudo apt install libdbus-1-3 libxcursor1 libxrandr2 libxi6 libx11-xcb1 libxkbcommon-x11-0`).
Without a keychain service, the token is kept in a private file in the
program's data folder.

To remove it: in the app, This computer, turn off "Start at login" and
choose "Disconnect this computer" (or run `naturae unlink`); quit; delete
this folder, and the data folder:
  Windows: %LOCALAPPDATA%\Naturae
  Linux:   ~/.local/share/naturae-transits

MIT licence; the licences of what the programs carry are in licenses/.
