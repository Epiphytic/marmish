# Owned onion foundation on Linux AMD64

On 2026-12-08, a private Deaddrop onion relay exercised the existing
Marmish foundation check. The source commits were
`612a05d624c0849a4b4cbf3bea4ff27ee481ba05` for Marmish and
`b38b2841b081952dc7728da391fe0e26fc7c6181` for Deaddrop.
Both test identities used independent Arti owners and disposable state. The
fixture bounded relay startup to 180 seconds and total lifetime to 360
seconds. Application traffic went to the owned onion endpoint.

| Stage | Observed result |
| --- | --- |
| Cold owner activation | 36.880 s |
| Alice to Bob encrypted exchange | 66 verified bytes in 2.160 s |
| Bob to Alice encrypted exchange | 66 verified bytes in 2.072 s |
| Warm owner activation | Deadline after one transport-error attempt and another timed-out attempt |

The native check ended after 255.535 seconds with category `deadline` at
`restart_activation_warm`. The outer supervisor exited after 269 seconds.
The native report verified state and runtime cleanup. The fixture supervisor
reaped its children and removed private state. The fixture's overall
readiness flag remained false because warm activation failed.

The observed failure occurred during reconnect, before a finite command
ran. The sample measures encrypted foundation exchange. The paired direct
and onion command timing campaign in the [reviewed plan](../phases/backlog-tor-command-timing.md)
still needs a qualified controlled route. This run does not change the
experimental Tor status or justify changing the command operation budget.
