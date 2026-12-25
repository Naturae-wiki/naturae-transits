Naturae command line
====================

`naturae` helps the planet search of naturae.wiki from a terminal or a
server, and reads the wiki's pages in a terminal.

Help the planet search
  naturae link                 connect this computer to your naturae.wiki account
  naturae work                 take stars, search them, send the results (Ctrl-C stops)
  naturae status               this computer and what it has sent
  naturae service install      run `work` at every start (systemd, launchd, Windows)

  On a server without a desktop, keep the token in a file:
    naturae link --no-browser --token-file ~/.config/naturae/token
    naturae work --token-file ~/.config/naturae/token
  (or set NATURAE_TOKEN_FILE once). The Linux build always keeps the token
  in a file, in the program's data folder when none is named.

Check the download
  The sum of the archive must be the one on its line in SHA256SUMS, on the
  same page as the download. If it is not, do not run the program.
  (install.sh does this by itself.)
    Linux     sha256sum -c --ignore-missing SHA256SUMS
    macOS     shasum -a 256 naturae-*.tar.gz
    Windows   Get-FileHash naturae-x86_64-pc-windows-msvc.zip   (PowerShell)

Read the wiki
  naturae search kepler        find pages
  naturae read <id or address> read a page (formulas as TeX)
  naturae subjects [<slug>]    the subjects, or the pages of one
  naturae popular              the most read pages of the last 30 days

Not signed yet: on macOS, a `naturae` downloaded with a browser needs
`xattr -d com.apple.quarantine naturae` once; on Windows choose "More info",
then "Run anyway". If Smart App Control is on (Windows 11), it can block
the program with no way past it: use the Linux download inside WSL, or wait
for the signed program.

Remove it
  naturae service uninstall    if you installed the service
  naturae unlink               disconnect this computer, delete its token
  then delete the program (install.sh puts it in ~/.local/bin/naturae) and
  its data folder:
    Linux     ~/.local/share/naturae-transits
    macOS     ~/Library/Application Support/wiki.Naturae.naturae-transits
    Windows   %LOCALAPPDATA%\Naturae
  The desktop app uses the same folder and the same connection: keep both
  if you still use it.

Every command has --help. Exit code 3 means the site needs a newer
version of the program.

MIT licence: see LICENSE.
