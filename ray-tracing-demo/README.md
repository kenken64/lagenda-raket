# Badminton Ray Tracing

A Rust desktop app with a 3D badminton court and animated player rendered through Vulkan GPU ray queries, an **Animation Lab** for the prerecorded GIFs in `../docs/animations`, and a **History** library drawn from `../history`.

## Run

From the repository root:

```powershell
.\ray-tracing-demo\dist\BadmintonRayTracing.exe
```

Or build and run the Rust source:

```powershell
cargo run --release --manifest-path ray-tracing-demo/Cargo.toml
```

The 3D view requires a Vulkan driver and GPU support for acceleration structures and ray queries. It was designed for the GeForce RTX 4060. If the device cannot provide those features, the app shows the initialization error; Animation Lab and History remain available. Keep the app folder beside `history` and `docs/animations` for the complete experience.

## Ray Traced Court

The 1920 × 1080 renderer samples each pixel twice. The shader traces visibility toward an overhead area light and side windows, and samples reflected geometry for the floor finish. The mat, painted lines, varnished boards, glazing and kit have separate material responses. The hall and moving player share a GPU acceleration structure. Filtered cord coverage keeps the fine net legible at a distance.

**Follow player** tracks two backward bounds to the rear baseline and the jump. The right foot lands first on each bound and stays behind the left through overhead contact. The legs switch in flight on the follow-through. **Fullscreen court** expands the 1080p frame to fit the monitor. Press Escape to return. During playback the renderer reprojects static surfaces from the preceding frame and rejects history at moving silhouettes.
Move **Camera distance** toward 3.5 m for a close view of the player. **Orbit angle** rotates the camera, and **Light position** moves the overhead light. Pause **Play smash motion** and drag the pose slider to inspect the stroke. The live court uses one GPU queue for ray tracing and drawing the window. Completed frames are presented in order with vertical sync. The frame-rate meter shows court animation frames per second (FPS), averaged over one second, in both windowed and fullscreen views. Image exports also perform a GPU readback.

### Original 3D models

The court, white racket, feather shuttle and player are built locally in metres. Standalone glTF 2.0 files are in `dist/models`. The player includes a 2.79-second high-jump smash with the racket using morph targets. The textured teal-and-navy kit includes an unnumbered V-neck shirt and matching court shoes. Its texture is embedded in the player GLB. The player coils toward the sideline, tracks the incoming high shuttle with his head and rotates through contact. The motion follows the 127-frame high-jump smash GIF, with contact at frame 71 (1.42 s). The recovery steps bring the athlete back to the starting mark for a continuous loop. Pause and choose **Show racket contact** to inspect the string bed. The racket handle and shuttle cork sit at their respective model origins. The exported court includes mesh netting and portable material colors. The renderer adds the surrounding hall, lighting and procedural surface finishes. Regenerate the files with `BadmintonRayTracing.exe --export-models`.

## Animation Lab

The GIF view demonstrates CPU downsampling, Catmull–Rom resizing, sharpening, and blended intermediate frames. It uses prerecorded animation, so its filters are independent of the ray traced 3D scene. Frame blending can ghost.

## History

The History tab opens the sourced Markdown collection inside the app: origins, a searchable year-by-year timeline, legendary players, competitions, equipment and rules, and brands. The **People & photos** view lists 62 named players and contributors from the collection, with 51 locally stored Wikimedia Commons thumbnails. Use the **Male** and **Female** tabs to browse the roster; each has numbered pages of nine people and its own search results. Select a person for the photographer, image page, and license. Where no clearly identified reusable portrait was available, the app displays a labelled placeholder. This keeps historical identities and image rights explicit.

The image attribution manifest is [`../history/people.json`](../history/people.json); a readable credit list is [`../history/portraits/README.md`](../history/portraits/README.md). `tools/collect_portraits.py` can refresh the collection from Wikidata and Commons. History content is a research snapshot dated 29 November 2026, not a live results feed.

## Verify

```powershell
.\ray-tracing-demo\dist\BadmintonRayTracing.exe --verify-ray
.\ray-tracing-demo\dist\BadmintonRayTracing.exe --verify-assets
.\ray-tracing-demo\dist\BadmintonRayTracing.exe --verify-history
```

`--verify-ray` renders the scene with shadows off and on, checks that shadow and player motion both change the image, and writes `dist/ray-traced-shadows-off.png`, `dist/ray-traced-shadows-on.png`, and `dist/ray-traced-player-action.png` for visual inspection. `--verify-assets` decodes every GIF in the animation folder.

`--verify-smash` renders a side-by-side sequence at reference frames 0, 50, 66, 71, 83 and 93, with the reference above each corresponding 3D pose. The output is `dist/smash-comparison.png`.
`--verify-history` checks that the year files, people index, portrait files, and photo attribution can be read.

## Source

- `src/main.rs`: desktop interface, animation player, verification commands
- `src/ray_scene.rs`: Vulkan device, scene geometry, acceleration structures, GPU readback
- `src/ray_scene.wgsl`: primary ray queries, shading, optional shadow queries
- `src/history_ui.rs`: history navigation, Markdown rendering, people and photo gallery
