Naturae
=======

Two programs for the planet search of naturae.wiki:

  naturae-app   the desktop app: link this computer, then it searches stars
                while it is open, and reads the wiki
  naturae       the same work and the wiki from a terminal (see `naturae --help`)

Start naturae-app and follow its first screen. Nothing needs installing.

Windows: the programs are not signed yet. When SmartScreen says it
protected your PC, choose "More info", then "Run anyway" (once for each).

Linux: the app needs the X11 libraries a desktop already has. On a minimal
system, install them first (Ubuntu and Debian:
`sudo apt install libxcursor1 libxrandr2 libxi6 libx11-xcb1 libxkbcommon-x11-0`).
Without a keychain service, the token is kept in a private file in the
program's data folder.

MIT licence; the licences of what the programs carry are in licenses/.
