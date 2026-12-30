# Security

PocketLattice runs on your computer and drives a phone through Android's debugging tool, so it is worth saying exactly what it does and does not do.

## What PocketLattice does

* Listens on `127.0.0.1` only. Requests must come from the page it served: every request carries a random token that exists only for that session, and requests with another `Host` header are refused.
* Runs `adb` with fixed commands: read system properties, CPU and memory information, the battery's state, whether battery saver is on, and the temperatures Android's thermal service reports; copy one file (two in a full study on phones that also run 32-bit programs) to `/data/local/tmp/pocketlattice`; run it; delete the folder.
* In a full study the benchmark also reads, from `/sys`, the processor's clock speed, the temperature sensors and the battery's temperature, current and voltage. It opens no network connection: the TLS handshakes it measures run between two halves of the same program, in memory.
* Writes one results file under `results/` on your computer.
* Makes one network request, and only if you click "Download it for me": Android platform-tools from `dl.google.com`.

## What it does not do

* It uploads nothing. Sharing a results file is something you do yourself.
* It does not install an app, change a setting, or need root.
* It does not read or store the phone's serial number or any other identifier, nor any of your files.

## The benchmark binary

`bin/pqbench-*` are built from `native/pqbench.c` and OpenSSL by `native/build.sh`. Their SHA-256 checksums are in `bin/*.sha256`, checked on every commit, and each results file records the checksum of the binary that produced it. You can rebuild them yourself.

## USB debugging

USB debugging gives a connected, authorised computer a shell on the phone. Switch it off when you are done, and revoke the authorisation if the computer is not yours.

## Reporting a vulnerability

Please open a private security advisory on this repository (Security, then "Report a vulnerability"), or contact the maintainers privately. Do not open a public issue for a vulnerability.
