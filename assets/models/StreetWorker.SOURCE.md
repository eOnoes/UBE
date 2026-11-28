# Street worker

Quaternius created the worker mesh, materials, skin weights and skeleton for the CC0 Ultimate Modular Men Pack. The GLB conversion used here comes from the Quaternius showcase. Its four skinned parts share the character skeleton. [Author and license](https://quaternius.com/packs/ultimatemodularcharacters.html) · [Pinned GLB](https://github.com/trebeljahr/quaternius-showcase/blob/0128ca510d653bb04d6d1e4885bd8890b5050b4f/public/glb/modular_men/Worker.glb) · [Showcase asset credits](https://github.com/trebeljahr/quaternius-showcase/blob/0128ca510d653bb04d6d1e4885bd8890b5050b4f/LICENSES.md)

The generator bakes the export's 100× unit conversion into vertex positions, joint translations, and inverse bind matrices. The armature and its four mesh nodes have unit scale.

UBE adds five in-place clips. Idle, Walk and Run loop. Attack returns to standing after one swing. Death ends on the ground. The character faces positive Z and the game controls world movement.

The reference walk is 3.0 m/s with 0.92 m of ankle travel over the planted 56% of a cycle. The reference run is 5.1 m/s with 1.04 m of ankle travel over the planted 42%. Each foot's phase is offset by half a cycle. The street blends these gaits from measured motor speed and adjusts the playback rate for intermediate speeds. Keep these distances and durations in sync with the generator and the street's locomotion calculation when reauthoring the clips.

To reproduce the asset, use Python with NumPy and SciPy and supply the pinned source file. The generator checks its SHA-256 before writing the result.

```text
python tools/generate_street_worker.py Worker.glb assets/models/StreetWorker.glb
```
