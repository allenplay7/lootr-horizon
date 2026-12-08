# Pinned Horizon Mod SDK inputs

Lootr 0.4.4 targets the December 6 Horizon build `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be` for Minecraft 26.3, mod API 0.2 and Rust 1.99.1. The Windows launcher's signed release catalog pins the SHA-256 of `sdk.json`. That index supplies the size and digest of each SDK input.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `sdk.json` | 5,407 | `6667c0cf727dc13950513dfb473ecb5c3b4fc82522fcb21114426a13692ec673` |
| `api-source.tar.xz` | 1,678,540 | `0699894c505dcabcc6e56b473c132d5763583d2bc08c58cb4e91a511de29985c` |
| `build-data.tar.xz` | 2,095,244 | `deb9c560d285b7a731fd48d45ada9021a68fe480c2130e40080febdf265ba6dc` |
| `surface.json` | 7,586,809 | `6a64c07622e6852a7f448657c4092ba3a074b7eeffce2d835fb277c0acbbe2e2` |

The API and build-data archives contain the upstream release bytes. The surface digest applies to the decompressed JSON. The upstream license texts are in `LICENSE` and `COPYING.GPL`. [SDK release index](https://dl.playhorizon.dev/sdk-11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/sdk.json) · [Horizon source](https://gitlab.com/horizon-rust/horizon/-/commit/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be)
