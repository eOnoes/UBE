# Building your game on Unbiased Bob Engine

Keep developing your game in its own repository. Use UBE as a Rust dependency for the native Windows runtime. Your first integration milestone is to run **one scene from your game, with one of your assets and one real player interaction**, from a packaged executable. You can keep designing levels, making art, and writing game rules while you bring up that scene.

## Which build to use

The tested reference for this handoff is UBE commit `15992d47976ad5fc36ea670af3a24dff85094c33` on Eddie’s local `phase-6b-gait` branch. Get read access to that checkout or a source copy at that revision. A public checkout may be at a different point. Record the engine revision alongside your game revision so another developer can reproduce the build.

Put your game repository beside the engine checkout. If the engine directory is called `UBE-gait`, add the following under your game's existing `[dependencies]` heading in `Cargo.toml`. Adjust the path to match your machine.

```toml
engine = { path = "../UBE-gait/crates/engine" }
```

In that engine checkout, **`docs/creating-a-game.md`, sections 1–5**, walks through a working Supply Room game from manifest to executable. **`docs/UBE-GAME-BUILDER-GUIDE.md`** describes the supported systems and their limits. The examples use the same public `engine` crate you will use. For a working city scene with prefab pieces, a door, characters and collision, start at `examples/street/README.md`.

## Who makes and owns the assets?

**The game team owns the production assets.** Make them yourself, commission them, or use a pack you have the rights to distribute. Keep editable originals with the game project or its art library. Put exported runtime files in the game's `assets/` directory. If someone on the engine side helps make a specific prop or texture, deliver the result to the game team in the same way.

| In the game repository | In the shared engine |
| --- | --- |
| Character and prop models, textures, animations, audio, UI art and attribution | Importers, material rendering, animation playback, audio playback and asset packaging |
| Level layouts, prefab composition, collision setup and interaction points | Scene and prefab systems, collision queries, character movement and input |
| Inventory, NPC behavior, quests, HUD content and the game data that must be saved | Fixed-step updates, HUD drawing and save/restore services |

For example, the game team makes the **door**, places its hinge and collider, and decides when it unlocks. UBE loads the mesh, draws it, updates collision, and provides the services the game uses to save its state. If the same door works loose but disappears from a packaged build, send that case to the engine team.

## Bring an asset into the game

1. **Try one representative asset first.** A textured doorway is a good test for an environment pack. For a character pack, try one rigged character with a clip you actually intend to use. Check scale, facing, pivot, materials and movement against your player in the running scene.
2. **Export the runtime model as glTF 2.0.** A self-contained `.glb` is convenient for handoff. For `.gltf`, include referenced buffers and textures under the game's asset root. Convert Blender, FBX or OBJ sources during authoring. Export normals. This engine revision accepts triangle lists, strips and fans.
3. **Register the asset.** With sibling folders as above, run the following in PowerShell from the game repository. Review the generated `.meta` files and commit them with the assets. Keep each sidecar when moving or renaming its asset. Give independently editable copies distinct IDs.

   ```powershell
   cargo run --manifest-path ../UBE-gait/Cargo.toml -p ube-asset --release --locked --offline -- new-meta --root ./assets
   cargo run --manifest-path ../UBE-gait/Cargo.toml -p ube-asset --release --locked --offline -- check --root ./assets
   ```

   Use the starter's `assets/budgets.toml`. Reference assets by paths relative to the asset root, such as `models/door.glb`. Keep third-party source, license and required credits with the asset, and check that the distribution includes the required notices.

### Package one art pack from a larger library

Run `python ../UBE-gait/tools/package.py --help` to check your version. If its asset-list help mentions `folder/`, you can select a complete directory with a trailing slash. For example, create a game-local file named `release-assets.txt` with these two lines:

    vendor/city-kit/
    fonts/

Pass the list to the packaging command below with `--asset-list release-assets.txt`. Keep the kit’s external buffers and textures in their original relative layout. Add separate lines for files your game needs elsewhere, including shared license files. When you select an individual model, the packager includes its adjacent same-stem source notice (`Door.SOURCE.md` beside `Door.glb`). Review `ASSET_NOTICES` in the distribution. The full-asset packaging command below also works with the original reference revision.

## Prove the first playable scene

Use your existing game's identity and rules. Implement the interaction through the public `GamePlugin` interface. For example, let the player approach a door, open it, and walk through. If the design needs a locked door, test the locked state too. If it promises persistence, close the game, relaunch it and verify the saved state.

From the game repository on Windows x64, run the development build, then package it. Use the engine checkout's Rust toolchain, the MSVC build tools, Python, cargo-about, cached Cargo dependencies, a game `Cargo.lock` and a game `LICENSE`. Replace the distribution name below with your own.

```powershell
cargo run --release
python ../UBE-gait/tools/package.py --manifest Cargo.toml --name "My Game"
```

Copy the **whole** `dist/My Game/` directory somewhere outside both repositories. Launch the executable there with the packaged `assets.pak`. Repeat the same interaction and compare the result with the development run. Games with custom component types stored in scenes or prefabs should follow the game-aware `--asset-tool` instructions in the walkthrough.

**Send back** the game and engine revisions, the scene and asset tested, the action you performed, and whether it worked in both builds. For an engine issue, include the smallest shareable example, the expected and observed behavior, and a log or screenshot. That gives the engine team a case it can fix while the game team continues work.
