# maid-studio

A Minecraft world as the front end for coding agents. Every agent is a maid with a desk in a studio: you see who works, who waits for you and who is done, read what she is doing on her screen, and give her the next task by talking to her. One studio building per project.

It runs on [Horizon](https://github.com/horizon-rust/horizon) (Minecraft: Java Edition rewritten in Rust) and on plain Fabric, uses the maids of [Touhou Little Maid](https://github.com/TartaricAcid/TouhouLittleMaid) in its [Orihime](https://github.com/Sh1roCu/TouhouLittleMaid-Orihime) Fabric port, and talks to a [T3 Code](https://github.com/pingdotgg/t3code) server.

**Status: early, in development.** There is no release and no installer for others yet. The code is tested on Windows with Minecraft 26.4.1 and one exact Horizon commit, named in each mod's `horizon-mod.toml`.

## Parts

| Folder | What it is |
| --- | --- |
| `mods/maid` | **Maidployee**, a Fabric mod in Java: agents as maids, their desks, screens and talk, the connection to T3 Code. The same jar for plain Fabric and Horizon |
| `mods/horizon-fabric-bridge` | **HorizonFabricBridge**, a native Horizon mod in Rust: starts a Java VM inside the game and connects the maid mod's and Maidployee's own Java code to Horizon |
| `mods/watch` | **HorizonWatch**, a native Horizon mod in Rust: play the same character from a small watch that draws the world itself. It has not run with a real watch yet |
| `shaderpacks/studio-light` | **Studio Light**, a Horizon shader pack for the studio: sun shadows aligned to the block pixels, light shafts, glow around lamps |

Tests that play the game are the scripts in each mod's `gate` folder. They need a local Horizon build and the player's own game files.

## Licence

[MIT](LICENSE), except one model file under CC BY-NC-SA 4.0 (non-commercial), named at the end of the licence file.

No files of Minecraft are included, and of the maid mod only that one changed model. Everything else is read from the player's own copies.

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft, and not affiliated with Horizon, T3 Code or Touhou Little Maid. Touhou Project belongs to Team Shanghai Alice.
