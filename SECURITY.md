# Security

Naturae runs on volunteers' computers and talks to naturae.wiki, so a security problem in this repository can reach many people. Please report it privately.

## How to report

Use GitHub's private vulnerability reporting: on this repository's **Security** tab, choose **Report a vulnerability**. If that button is not there, open a public issue that says only "security report, please contact me", with no details, and we will reach you privately. Do not put the details of a security problem in a public issue.

Please say what you found, how to reproduce it, and which version (`naturae --version`, or About in the app) and platform you used. We answer as soon as we can; this is a small volunteer project, so give us a reasonable time to fix it before you tell anyone else.

## What counts

- The programs in this repository: the command-line program `naturae`, the desktop app, the phone library and the engine.
- How they handle the light-curve files they download, the reports they send and the device token they keep (in the system keychain).
- The packages and the release workflows (`.github/workflows/release*.yml`, `packaging/`).

The site (naturae.wiki) has its own repository; problems with the site itself go there, by the same private route.

## What to know

- The 0.1.1 packages are **not signed** with a developer certificate: signed ad hoc on macOS, not signed on Windows. Check every file against `SHA256SUMS` from the release before you open it. A file that does not match is not ours.
- The programs read only public TESS data and send only the reports, their file digests, the program's version and the platform (`docs/volunteer-quickstart.md`).
