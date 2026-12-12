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


## Disposable installed gameplay

Use the runner's service-account checkout, not a machine user's
desktop checkout. Prepare resources with the nightly's
`horizon-prepare.exe` and its matching Minecraft client assets in a
runner-readable fixture directory outside the repository. The resource
directory must contain `horizon-prepare.json`, `horizon-resources.json`
and `data/`. It is input only. Use checked, trusted candidate and
baseline packages with their own SHA-256 values and a disposable output
directory. The native route compiles the archive's Rust code.

Run the native upgrade and the Wasm upgrade separately. The published
v0.4.4 package was native only, so start both upgrades from that
published package. A locally built v0.4.4 Wasm fixture for the Linux SDK
is not a substitute for Windows. The Windows Nightly refused its
`std::process::abort` import before Lootr could open the world.

```powershell
python tools/check_windows_gameplay.py --native --candidate ./lootr-0.4.5.hmod --baseline ./lootr-0.4.4.hmod --resources $env:LOOTR_QA_RESOURCES --output-dir $env:RUNNER_TEMP
python tools/check_windows_gameplay.py --baseline-native --candidate ./lootr-0.4.5-wasm.hmod --baseline ./lootr-0.4.4.hmod --resources $env:LOOTR_QA_RESOURCES --output-dir $env:RUNNER_TEMP
```

The fixture installs into isolated directories. It starts the pinned host
and two offline loopback Survival players with separate identities. It
checks independent Lootr claims, the preserved seed and vanilla control
barrel, and the absence of duplicate items across stops and restarts. The
fresh and upgrade saves are created under the output directory. A
successful run records the pin, mode, input hashes, and scenarios in
`result.json`. This is dedicated-server gameplay evidence, not an
authenticated LAN, graphical launcher or trapped-chest result.
