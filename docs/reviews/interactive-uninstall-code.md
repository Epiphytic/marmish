# Interactive uninstall code review

Beads issue `marmish-bvz`. Scope includes the native launcher, installer
transaction, selected-profile purge, command-engine quiescence, platform
credential helpers, and their recovery tests.

Agy Gemini 4 Neon High could not read source in the headless auto session
because the tool permission request was denied. Claude Code Opus reviewed the
integrated implementation in auto mode.

The first Opus review requested that the Linux credential binding survive a
provider restart. The revised binding uses the D-Bus machine ID and exact
collection metadata, and checks the provider's current unique owner during
each helper call. The same review prompted reverse-order release of the
engine locks and an explicit binary-only retry message after completed
profile erasure.

The second review confirmed restart recovery in a disposable GNOME Keyring
and private D-Bus session. It found that a definite missing result could be
treated as recovered deletion on a later run. Each key now has to pass a
read-only presence check before delete intent is recorded. A newly issued
definite refusal restores pending state. Recovery of an absent Nostr key
checks the separate SQLCipher item against its original proof. The tests
cover wrong-collection refusal and repeated missing-key refusal.

On the third review, Claude Code Opus **approved** the integrated phase and
independently reran the provider and installed-package regressions. There
are two recovery limits to consider before merging. A pending Nostr delete
cannot be recovered automatically if its SQLCipher witness was also removed
out of band. After an uncertain final SQLCipher delete, replacing the
keyring with one that exposes indistinguishable collection metadata can
also be indistinguishable from successful deletion. macOS Keychain
erasure remains untested on hardware.
