# scs-inspect

Looks inside the game's archives. Read-only, so it can be pointed at the game folder safely.

```text
scs-inspect info    <archive>
scs-inspect ls      <archive> [path]
scs-inspect cat     <archive> <path>        raw bytes to stdout
scs-inspect texture <archive> <path>        "<w> <h>" on stderr, RGBA bytes on stdout
scs-inspect hash    <archive> <path>        the path's hash and whether the archive has that entry
scs-inspect verify  <archive> [--no-read]   every listed file is found and, unless --no-read, inflates
```

`texture-large` and `texinfo` also exist and are not in the usage text. It never writes a file.
