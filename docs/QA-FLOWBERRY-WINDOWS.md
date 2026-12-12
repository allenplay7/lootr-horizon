# Flowberry Windows verification

The `Lootr Windows runner preflight` workflow uses the repo's
`self-hosted`, `windows`, and `flowberry-windows` runner labels. It is
manual on the default branch and can be replayed by pushing a reviewed
workflow change to `qa/flowberry-lootr`. It does not accept pull-request
events. The normal public pull-request checks still use hosted runners.

The job runs the Windows loopback ownership and release-verifier unit
tests from the Actions checkout. It then downloads the signed-index
Horizon runtime and the exact Rust and MinGW runtime dependencies
pinned by its launcher. It checks bytes and SHA-256 before unpacking and
runs the Windows executable's `--launch-api` command in a temporary
profile. It does not install a toolchain machine-wide, modify the desktop
working tree, or open or copy saves. The account running the Actions
service needs Git, curl and Python 3.12 or later.

A preflight pass proves the Windows executable starts and reports the
expected Minecraft and mod API. It is not a package install, a game
launch or a LAN result. To run installed gameplay, stage the pinned
Horizon 26.3 prepared resources and compatible checked packages in a
fixture location readable by the runner account. Graphical or
authenticated LAN coverage needs an interactive session and separate
test profiles. See the
[disposable two-client procedure](QA-TRAPPED-MULTIPLAYER.md).
