# UBE district benchmark

Use the same ZIP on each Windows PC you want to compare. The release game streams two districts with 5,000 props while 50 characters patrol at dusk. Each curb has four street lamps. The sun casts three cascaded shadows and the camera carries a shadow-casting flashlight. It measures the intervals between presented frames, frames at district transitions and engine and process memory over time.

1. Extract the whole ZIP into a writable folder. The kit includes the compiled Windows driver. A kit containing the `runtime` folder also includes Python. The smaller kit uses an installed Python 3.11 or newer. The native game requires the Microsoft Visual C++ x64 runtime libraries.
2. Close other games and GPU-heavy applications. Leave room on the desktop for a 1920 × 1080 client window.
3. Double-click **Run District Check.cmd** and leave the desktop idle. The driver runs for 15 minutes at 1280 × 720, then for 15 minutes at 1920 × 1080. For a 45-second rehearsal at each size, run `"Run District Check.cmd" rehearsal` from that folder.
4. Keep the timestamped JSON report and its companion folder under `artifacts/bench`. Record whether you used a physical machine or a guest. The pair report includes the executable hash, CPU, Windows memory figures, firmware manufacturer and model where available, graphics adapter and driver-reported dedicated memory. Virtual machines can report the host GPU name with a different memory allowance.

Each resolution needs a frame p95 of at most 16.7 ms, a p99 of at most 33.3 ms and a longest district transition of at most 50 ms. Each run counts the distinct prop and building placements in the two streamed scene files. Expect 2,500 props, five buildings and four lamp placements per district. The report includes the peak draw count for each sun shadow cascade and the flashlight. A full run checks whether memory stabilizes after warm-up. Short runs report `memory_met` as null. Engine CPU, GPU and audio pool samples, Windows process memory and graphics adapter capacity are separate measurements.

In each resolution's JSON entry, `intervals_by_residency` gives the frame count, p50, p95, p99, maximum and counts above 16.7 and 33.3 ms. A frame that presents one or more district changes counts once under `boundary`. The other groups are `west`, `east` and `both`, according to the districts in memory. Only observed groups appear. These are intervals between presentations. A slow interval can include work from several systems.

UBE's proposed minimum PC has a Ryzen 5, 32 GB of RAM and an 8 GB GPU. Use measurements from that hardware to assess support.

Build the offline kit on the development PC with
`python tools/package_district.py --python-embed <path-to-zip>`.
Use the Windows x64 embeddable ZIP from the
[CPython 3.14.10 release](https://www.python.org/downloads/release/python-31410/).
The packager verifies the published SHA-256 before using the archive and
includes its license. Both kit variants build the window driver on the
development PC.
