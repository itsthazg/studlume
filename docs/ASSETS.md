# Asset Inventory

This file inventories every non-code asset bundled in the repository and the
APK, with its source, license and processing. No Mojang or other game files
are bundled, and no assets are downloaded at runtime.

## Bundled assets

| Path | What it is | Source | License / terms | Processing |
| --- | --- | --- | --- | --- |
| `assets/fonts/Baloo2-Regular.ttf`, `Baloo2-Medium.ttf`, `Baloo2-SemiBold.ttf`, `Baloo2-Bold.ttf`, `Baloo2-ExtraBold.ttf` | Baloo 2 UI font, five static weights (Medium is the default UI face) | Baloo 2 by Ek Type (user-supplied font folder) | SIL Open Font License 1.1 — [`assets/fonts/OFL.txt`](../assets/fonts/OFL.txt) | Copied unchanged |
| `assets/skybox/day.png` | Painted daytime sky cubemap | FreeStylized Skybox 05 (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use); the page discloses generative-AI assistance combined with traditional painting | 2K equirectangular pack converted offline to a 512 px-per-face stacked cubemap PNG (`+X,-X,+Y,-Y,+Z,-Z`) |
| `assets/skybox/dusk.png` | Painted golden-hour sky cubemap | FreeStylized Skybox 81 (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use); generative-AI disclosure on the page | Same 512 px stacked cubemap conversion |
| `assets/skybox/night.png` | Painted night sky cubemap | FreeStylized Skybox 85 (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use); generative-AI disclosure on the page | Same 512 px stacked cubemap conversion |
| `assets/textures/grass_color.png`, `assets/textures/grass_normal.png` | Grass albedo and normal maps for the Forest floor | FreeStylized Grass 01 1K PBR set (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use) | Downscaled to 512 px; the base color is applied at white tint |
| `assets/textures/baseplate.png` | Dark-gray checker baseplate texture | Original project artwork derived from the user-supplied `/sdcard/project/prototype.png` | Project asset (MIT OR Apache-2.0); not third-party | 1024 px source downscaled to 512 px |
| `assets/models/barrel/barrel.gltf`, `barrel.bin`, `base_color.png`, `normal.png`, `metallic_roughness.png` | Stylized barrel prop | FreeStylized Barrel M3 (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use) | FBX converted to glTF; textures downscaled to 512 px; metallic/roughness packed |
| `assets/models/bench/bench.gltf`, `bench.bin`, `base_color.png`, `normal.png`, `metallic_roughness.png` | Stylized stone bench prop | FreeStylized Stone Bench 01 (freestylized.com) | Royalty-free per the asset page (free for commercial and non-commercial use) | Same conversion and texture packing |
| `assets/models/nature/BirchTree_1.gltf`/`.bin`, `BirchTree_2.gltf`/`.bin`, `PineTree_1.gltf`/`.bin`, `Rock_1.gltf`/`.bin`, `Rock_2.gltf`/`.bin` | Stylized trees and rocks for Forest | Quaternius Ultimate Nature Pack (opengameart.org mirror) | CC0 1.0 / public domain (no attribution required) | Z-up FBX sources converted to glTF with a -90° X rotation on the root node; bundled as glTF + bin |
| `assets/models/character/rogue.glb` | Animated hooded rogue character (`Idle`, `Walking_A`, `Running_A`, `Jump_Idle`) | KayKit Adventurers `Rogue_Hooded.glb` by Kay Lousberg (GitHub mirror of the free pack) | CC0 1.0 / public domain (no attribution required) | Bundled as the original GLB |
| `assets/studlume/splash_background.png`, `splash_sl.png`, `splash_text.png` | Splash layers (`SBLS.xml`): full-bleed background 1080x2400, SL monogram 773x676 RGBA and `StudLume` wordmark 2324x701 RGBA | User-supplied `/sdcard/project/boot/` (`background.png`, `SL.png`, `text.png`) | Project asset (MIT OR Apache-2.0); not third-party | Copied unchanged and renamed for `src/loading/mod.rs` |
| `assets/studlume/loading_landscape.png`, `loading_portrait.png` | Pre-composed loading artwork (2400x1080 and 1080x2400) | User-supplied `/sdcard/project/boot/` (`boot2.png`, `boot1.png`) | Project asset (MIT OR Apache-2.0); not third-party | Copied unchanged and renamed; chosen by window aspect |
| `android/app/src/main/res/mipmap-*/ic_launcher.png`, `ic_launcher_round.png` | Android launcher icons (mdpi 48, hdpi 72, xhdpi 96, xxhdpi 144, xxxhdpi 192 px) | User-supplied artwork `/sdcard/project/icon.png` (1024x1024, opaque RGBA) | Project asset (MIT OR Apache-2.0); not third-party | Flattened to RGB and Lanczos-downscaled to each density as PNG; full-bleed artwork, square and round copies identical |

Notes:

- "Royalty-free per the asset page" means the site's stated license permits
  free commercial and non-commercial use of the downloaded assets. Keep the
  original source pages and their license terms on record for redistribution;
  the FreeStylized skybox pages additionally disclose generative-AI assistance
  in their creation, which is noted above.
- CC0 assets require no attribution; the authors are credited above and in
  `docs/DECISIONS.md` anyway.
- `assets/` is packaged into the APK by `android/app/build.gradle`
  (`sourceSets.main.assets.srcDirs += files('../../assets')`). Font files are
  also included via the same asset directory.

## Source dependencies

Crates are resolved from crates.io and pinned in `Cargo.lock`; they are not
vendored in this repository. The direct dependencies are:

| Crate | Version | License |
| --- | --- | --- |
| `bevy` (and `bevy_render`) | 0.20.1 | MIT OR Apache-2.0 |
| `avian3d` | 0.8.0 | MIT OR Apache-2.0 |
| `libc` (Android only) | 0.2.x | MIT OR Apache-2.0 |

Every transitive crate in `Cargo.lock` retains its own license, and `cargo
metadata`/`cargo deny` can regenerate the complete dependency license list for
release audits.
