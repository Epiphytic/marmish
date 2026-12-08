# Linux AMD64 installed command check

On 2026-12-08, the native installer and installed command check passed for
source `bfd96756d475f83fffc6fe5fd81f7ae69d99f2f2`, version 0.3.1. The
locked release build used Rust 1.97.1 on Ubuntu Linux AMD64 with glibc 2.39
and took 4 minutes 33 seconds. The release tool produced the three native
binaries, the Linux archive and its manifest. The installer template used
the actual Linux manifest digest and placeholder digests for the two
unavailable platforms. It ran in local asset mode with fresh private
directories and file key storage. The installed launcher reported the
expected version, platform and source commit.

The installed launcher ran the built-in `command-check` with disposable
profiles against `wss://relay.eu.whitenoise.chat/`, with Tor off. The full
check took 39.646 seconds, including setup and cleanup.

| Check | stdout | stderr | Exit status | Elapsed |
| --- | ---: | ---: | ---: | ---: |
| Running command recovery | 27 B | 25 B | 7 | 12.516 s |
| Literal arguments | 53 B | 0 B | 0 | 3.155 s |
| Binary stdin round trip | 16,384 B | 0 B | 0 | 5.770 s |
| Stderr and exit status | 0 B | 12 B | 7 | 3.522 s |

The binary probe measured 2,839 B/s over one small transfer, including
per-command and relay overhead. During recovery the worker executed once,
identical requests attached to the existing execution, and conflicting local
and remote requests were refused. The check verified recovered output and
reported complete engine shutdown, MDK shutdown and cleanup of runtime and
state directories.

This run covers one local installer target and one finite command cohort.
The multi-platform install matrix, managed lifecycle, keychains and other
candidate cohorts require their own evidence.
