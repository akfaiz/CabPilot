# Security policy

## Supported versions

Security fixes go into the [latest release](https://github.com/akfaiz/CabPilot/releases/latest) only. CabPilot looks for it once a day unless that is switched off, but installs it only when asked, so check that you have that version before you report a problem.

## Report a vulnerability

Please do not open a public issue. Use the [private report form](https://github.com/akfaiz/CabPilot/security/advisories/new) (**Security**, then **Report a vulnerability**). Only you and the maintainer can read the report.

Tell what you can of:

- the part it is in: the desktop app, the Android app, the game plugin, the connection between them, or the reading of game and mod files;
- the version of CabPilot, and of Windows, Linux or Android;
- the steps to reproduce it, and what an attacker gains;
- a fix, if you have an idea for one.

Leave out pairing links, tokens, keys, profile names and account ids. If one of them has already been in a log, an issue or a chat, treat it as exposed: [Pairing and device tokens](docs/security.md#3-pairing-and-device-tokens) says how to end it.

CabPilot has one maintainer, so there is no promised response time. Please give a fix time to be released before you publish the details. You are named in the release notes if you wish.

## What counts

[docs/security.md](docs/security.md) has the threat model, the rules CabPilot keeps and the limits it sets. A way around any of them is worth a report, for example:

- reaching the PC's server or the truck's data without being a paired device;
- pairing a device without approval on the PC;
- a game file, mod, profile or map package that makes CabPilot run code, write outside its data folder or read files it should not;
- making the plugin do more in the game than press the buttons on its list.

Out of scope are malware that already runs as the user of the PC, an attacker at the PC itself and a rooted Android device. That the Windows installer is not signed is known.
