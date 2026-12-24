The `naturae` command line: the planet search of naturae.wiki without the desktop app, and the wiki in a terminal.

Install on Linux or macOS:

```
curl -fsSL https://github.com/Naturae-wiki/naturae-downloads/releases/latest/download/install.sh | sh
```

Or download the archive for your system below, unpack it and put `naturae` on your PATH. Check the download against `SHA256SUMS`.

Then `naturae link` and `naturae work`. On a server: `naturae link --no-browser --token-file ~/.config/naturae/token`, then `naturae service install --token-file ~/.config/naturae/token`.

The macOS and Windows programs are not signed yet: on macOS run `xattr -d com.apple.quarantine naturae` once; on Windows choose "Run anyway" (Smart App Control, where it is on, can block them: use the Linux build inside WSL).
