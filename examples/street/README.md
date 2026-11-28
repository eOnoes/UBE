# Integrated street

The shipped room, stair and sidewalk geometry is an instance of
`assets/prefabs/integrated-street.prefab.json`. Its 23 named pieces have
colliders and stable member keys. Edit the member transforms in the prefab to
change this street or place the same prefab in another district. Preserve its
sidecar and member keys when moving assets. The door hinge, NPC, trigger,
storage and other interactive objects are separate scene entities owned by the
game. The ground and crate can also use cooked mesh collision.

`create_from_assets` loads this layout from the selected loose root or pack.
Older street content with no shell prefab still uses its original layout.


Run from the repository root with `cargo run --release -p engine-street`. This keeps the development save profile and F3 workspace under `artifacts/runtime/integrated-street`.

To build a portable Windows copy, run the following from the same directory:

```powershell
python tools/package.py --package engine-street --name "Integrated Street" --asset-list examples/street/package-assets.txt
```

Copy the complete `dist/Integrated Street` directory to the destination PC and open `Integrated Street.exe`. The executable discovers the adjacent asset pack, including both animated characters, the UI font and footsteps. The portable game keeps settings, saves and F3 workspace edits in `%APPDATA%/ubeexamples/integratedstreet/`. The `logs` folder in that profile retains the engine output after the window closes. If the game cannot start its graphics device, the Windows message identifies the active log file when available. A development run and an installed run can use separate profiles on the same PC.

This public-engine example combines two rooms, an upper floor reached by twelve
20cm stairs, a sidewalk curb, a real motorized dynamic hinge, a pushable crate,
a player-filtered trigger, registered storage and an NPC with saved navigation
goals. The original `street_blockout` movement course remains unchanged.

Use WASD to move, hold RMB to look, press V to change camera, Space to jump
and Shift to sprint. Aim the crosshair at storage or the door and press E when
the prompt appears. R also collects one supply from targeted storage. The item
must be in sight and within 2.5 m of the player's eyes. F toggles NPC follow,
and N cycles the waypoints, including upstairs. F6 saves and F7 restores slot 1.
F2 opens the settings menu. The control hints and interaction prompt use the current bindings, including changes restored on the next launch. F3 toggles the navigation inspector. NPCs can use the doorway once the hinge
swings clear. Closing the door immediately triggers a route update.

Press J to play the player's attack once. Holding J lets the attack finish and the
player return to locomotion. Press K to preview the NPC's death animation. The
NPC cancels its route and stays down. Press K again to recover, then F or N to
send it moving. Saving mid-action retains both characters' playback positions.

Both actors use the StreetWorker rig. The camera starts behind the player.
Their idle, walk and run poses follow measured movement. Game rules, counters, door intent and storage
are game-owned; native bodies, constraints, actors, navigation and complete saved
session coordination come only from the public `engine` facade.

The optional `engine-street-check` binary supports `interaction`, `prepare`,
`create`, `restore` and `replay` with `playtest-headless,asset-tools`. Its checks cover
original model files, source-free cooked loose files and a packed archive. Create
and restore run in separate processes; replay compares 600 ticks of scene/game
state and five rendered frames. Both the walkthrough and the playable game register
the footstep and crate-impact cues. The walkthrough disables the physical audio
device and loads the registered clip from the supplied asset root. The playable
game opens an available device. These checks open no desktop window.

Release and debug passed the interaction, save, restore and replay checks for
all three variants. The Phase 5 checkpoint records the source and binary scope.
The save loader migrates version 1 follow intent into version 2.
The packaged release and loose-asset debug builds also passed native Windows checks for F3 navigation overlays, saving the editable scene, and restoring a game in a fresh process. The full engine desktop suite is tracked separately in the Phase 5 checkpoint.
