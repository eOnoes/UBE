# Original Audio Lab sounds

These sounds were synthesized for UBE and use this repository's MIT license; no third-party recordings or samples are included.

- audio-lab.ogg:90-second mono48kHz quiet three-tone background bed, cooked with the pinned native UBE Vorbis cooker.100ms edge fades; seamless looping is not claimed. SHA256 c0135bd513cdb91f55aebc71cc5622a081f52c488ef071fdb8a7789bd18f7fb5.
- audio-lab-probe.wav:one-second mono48kHz PCM16 beacon, with a350ms tapered rising chirp followed by silence. SHA256 85e5937b15c9888cdb1f52035406551b269214b3c2ea0ba69cfd05e97aa192bc.

Reproduce from a fresh artifact directory with `python tools/generate_audio_lab.py artifacts/audio-lab-regenerated`; the tool uses the existing release native cooker and preserves byte-identical checked-in assets. Temporary source WAVs/cook metadata/cache stay in artifacts. It does not create or rewrite shipped asset IDs. Metadata sidecars give the two shipped resources their own stable IDs.

Run the public demo with `cargo run -p engine-sandbox --release -- --audio-lab`. This opens a game window and Optional audio devices; run it when the desktop is available. The automated headless checks do not constitute human listening acceptance.
