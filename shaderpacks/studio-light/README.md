# Studio Light

A Horizon shader pack (shader API 0.2) for the studio in the forest: sun shadows aligned to the pixels of block faces, light shafts, a soft glow around lamps, gold evenings and clear noons.

Install: copy this folder into `shaderpacks/` beside `options.txt`, then pick it under Options > Video Settings > Shaders > Shader Packs.

## Options

| Option | Default | What it does |
| --- | --- | --- |
| Sun shadows | on | The shadow map and its pass. Off: no map is drawn and nothing is shadowed |
| Light shafts | 1.0 | Lit air toward the sun. 0 skips the pass |
| Glow | 1.0 | Halo around lamps and very bright places. 0 skips its three passes |
| Lamp warmth | 1.0 | Colour and strength of block light |

## Passes and their cost

| Pass | Size | Work | Memory it adds |
| --- | --- | --- | --- |
| Shadow map | 1024 x 1024, 64 blocks across | the terrain in the light's square, again each frame | 16 MB: depth 4, plus 12 for the translucent maps the engine makes although the pack reads neither |
| Sky | full | vanilla's colour plus one term around a low sun | none |
| Terrain | full | one filtered shadow read a fragment | none |
| Entities | full | one filtered shadow read a fragment | none |
| Shafts | 1/4 a side | 14 shadow reads a pixel | one target |
| Glow bright, blur across, blur down | 1/4 a side | 4, 5 and 5 reads a pixel | two targets |
| Composite | full | scene, 4 texels of shafts, 1 of glow | none |

A quarter-size target is 1.0 MB at 1920 x 1080 and 1.8 MB at 2560 x 1440. On a GTX 1080 Ti at 1920 x 1080 the pack added about 90 MB of VRAM and 0.3 to 0.6 ms of GPU time.

The terrain stage reads the vanilla vertex colour (`shaded_tint`) and never `tint`, `shade`, `ao` or `face`: those would make terrain take a third more memory.

## Files beside the pack

- `scene.py`: a small glass and steel house with lamps, a desk and trees, as `horizon-ctl script` lines for a creative superflat world.
- `gate.py`: runs the game with the pack off and on, takes the screenshots and measures. `python gate.py` prints `GATE H9 PASS` or `GATE H9 FAIL <why>`.
