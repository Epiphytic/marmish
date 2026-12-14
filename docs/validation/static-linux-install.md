# Static Linux installer validation

Local candidate builds in the `feature/embedded-keyring` worktree used the
locked dependencies, Rust's bundled musl CRT and Zig 0.15.2 for C dependencies.
These were disposable builds carrying the existing `0.3.2` version string.
The published 0.3.2 release and its installer pins are separate.

| Check | Result |
| --- | --- |
| x86-64 and ARM64 musl CLI, daemon and worker | Built and inspected for ELF architecture and absence of an interpreter or dynamic dependencies. ARM64 was cross-compiled. |
| x86-64 UBI 9.8 userspace | An unprivileged process reported glibc 2.34. The published GNU 0.3.2 binary failed loader checks. The static candidate started successfully. |
| x86-64 installer in UBI | The default and `--static` installed the musl candidate. The default still succeeded with only the GNU manifest available from the GNU bundle. Explicit `--dynamic` refused before installation. |
| x86-64 installer on newer glibc | The same version switched GNU to static and back, preserved the profile bytes and respected the active variant. Simulating older glibc selected static over a GNU install. The previous CLI refused an active musl receipt and could read the prefix again after switching back to GNU. |
| Static server and client | A live command check passed with disposable keys and explicit White Noise relay selection. It covered literal arguments, exact binary output, stderr and nonzero exit, replay rejection and a daemon restart. |
| Installed static embedded keyring | The UBI PTY suite passed with an independent named profile, terminal restoration, wrong-passphrase and lease refusal, foreground reuse, and clean shutdown. |
| GNU and static interoperability | GNU client to static server and static client to GNU server both preserved exact literal arguments with spaces, shell punctuation and UTF-8. |
| Bare client invocation | The Linux executable printed the same stdout as `--help`, with exit 0 and empty stderr, when HOME was a regular file and the XDG paths were inaccessible. This integration test also runs in the macOS release job. |

Single observations on the same relay give a preliminary comparison. Times
include relay and transport overhead. The finite command check transferred
16 KiB and does not measure sustained streaming throughput.

| Measurement | GNU | Static |
| --- | ---: | ---: |
| Full command check | 40.773 s | 41.966 s |
| Literal argument command | 2.967 s | 3.646 s |
| 16 KiB output | 3.417 s | 5.041 s |
| Mixed variant command | 6.543 s (GNU client) | 6.608 s (static client) |
| Mixed variant 8 KiB byte-exact stream round trip | 645 B/s (GNU client) | 648 B/s (static client) |

The local stripped debug asset totals were 213,012,072 bytes for GNU and
198,938,993 bytes for static x86-64. Optimized release sizes will come from CI.

The release gate adds native UBI installer and live transport qualification
on both Linux architectures, plus installed streaming and timing observations.
The local test used the host kernel and x86-64 userspace only. Native ARM64,
macOS and the full release candidate still require CI qualification.
