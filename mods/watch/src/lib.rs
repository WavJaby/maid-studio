//! HorizonWatch probe (plan/mods/watch W1, W2a). Driven by lines appended to `<game>/watch-probe.txt`; answers on stderr as `[watch] ...`.
/// Not `eprintln!`: it panics once the launcher holding the other end of the pipe is closed, and that ends the game.
macro_rules! say {
    ($($a:tt)*) => {{
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[watch] {}\n", format_args!($($a)*)));
    }};
}

mod aim;
mod blocks;
mod camera;
pub mod faces;
mod input;
mod png;
pub mod scene;
pub mod set;
pub mod shapes;
mod stats;
pub mod textures;
mod world;

// public: the mixin helpers call them from inside the game
pub use camera::{Shot, VIEW_ID, after_submit, arrived, begin_shot, end_shot, format, free_buffer, set_poll, unreadable, view_request};
pub use scene::Quad;
pub use world::{quads, wants_quads};

use mod_api::{self, *};
use std::path::PathBuf;
use std::sync::OnceLock;

static CONTROL: OnceLock<PathBuf> = OnceLock::new();

#[derive(Default)]
struct HorizonWatch {
    read: std::sync::atomic::AtomicUsize,
    /// Last pick and break state said, so that only changes are printed.
    picked: std::sync::Mutex<String>,
    breaking: std::sync::Mutex<String>,
}

#[mod_api::horizon_mod]
impl Hooks for HorizonWatch {
    fn register(&self, _: &mut dyn Registrar, context: &RegistrationContext) {
        match context.instance_dir() {
            Ok(InstanceDirectory::Windows(units)) => {
                use std::os::windows::ffi::OsStringExt;
                let _ = CONTROL.set(PathBuf::from(std::ffi::OsString::from_wide(units)).join("watch-probe.txt"));
            }
            _ => say!("no game folder: the probe cannot be driven"),
        }
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, _: &mut RenderFramePreEvent) {
        input::watchdog(host);
        let pose = host.local_player().and_then(|player| {
            let eye = player.entity().eye_position(host)?;
            let [yaw, pitch] = host.local_rotation()?;
            Some((eye, yaw, pitch))
        });
        camera::pose(pose);
        world::frame(host);
    }

    fn render_frame_post(&self, _: &mut dyn ClientHost, _: &mut RenderFramePostEvent) {
        camera::frame_done();
        stats::frame();
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        self.commands(host);
        input::tick(host);
        input::watchdog(host);
        let state = host.local_player().and_then(|p| p.block_breaking(host));
        let state = match state {
            Some(BlockBreakingState::Breaking { position, progress, .. }) => format!("{} {} {} progress={progress:.1}", position.x, position.y, position.z),
            _ => "idle".into(),
        };
        changed(&self.breaking, "breaking", state);
    }

    fn client_crosshair(&self, host: &mut dyn ClientHost, event: &mut ClientCrosshairEvent<'_>) {
        let Some(point) = input::aim() else { return };
        *event.target = aim::pick(host, point);
        changed(&self.picked, "aim", aim::name(event.target.as_ref()));
    }

    fn movement_input_v2(&self, _: &dyn ClientHost, event: &mut MovementInputV2Event) {
        if let Some([forward, sideways]) = input::walk() {
            (event.forward, event.strafe) = (forward, sideways);
        }
    }

    fn client_block_changed(&self, _: &dyn ClientHost, event: &mut ClientBlockChangedEvent<'_>) {
        blocks::changed([event.pos.x, event.pos.y, event.pos.z], event.predicted);
        world::changed([event.pos.x, event.pos.y, event.pos.z]);
    }

    fn client_chunk_load(&self, _: &mut dyn ClientHost, event: &mut ClientChunkLoadEvent<'_>) {
        blocks::client_load(event.chunk);
        world::loaded(event.chunk);
    }

    fn client_chunk_unload(&self, _: &mut dyn ClientHost, _: &mut ClientChunkUnloadEvent<'_>) {
        blocks::client_unload();
    }

    fn chunk_load(&self, _: &mut dyn ServerHost, _: &mut ChunkLoadEvent<'_>) {
        blocks::server_load();
    }
}

impl HorizonWatch {
    /// The new whole lines of the control file.
    fn commands(&self, host: &mut dyn ClientHost) {
        use std::sync::atomic::Ordering::Relaxed;
        let Some(text) = CONTROL.get().and_then(|p| std::fs::read_to_string(p).ok()) else { return };
        let done = self.read.load(Relaxed).min(text.len());
        let Some(end) = text[done..].rfind('\n') else { return };
        self.read.store(done + end + 1, Relaxed);
        for line in text[done..done + end].lines() {
            command(host, line.trim_end());
        }
    }
}

fn changed(last: &std::sync::Mutex<String>, what: &str, now: String) {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if *last != now {
        say!("{what} {now}");
        *last = now;
    }
}

fn pair(text: &str) -> Option<[f32; 2]> {
    let (a, b) = text.split_once(',')?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

fn command(host: &mut dyn ClientHost, line: &str) {
    say!("command {line}");
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        "view" => camera::switch(rest != "off", rest == "wide"),
        "save" => camera::save_next(rest.into()),
        "release" => input::release(rest == "on"),
        // turn YAW,PITCH (degrees from where the view is)
        "turn" => pair(rest).map_or_else(|| say!("turn: bad {rest}"), |d| input::turn(host, d)),
        "cap" => {
            let set = rest.parse().map(|fps| host.set_client_option(ClientOption::MaxFps, ClientOptionValue::Int(fps)));
            say!("cap {set:?}");
        }
        "blocks" => blocks::time(host, rest),
        "keep" => blocks::keep(host),
        "check" => blocks::check(host, rest),
        "dump" => world::dump(host, rest),
        "live" => world::live(rest != "off"),
        "measure" => {
            let (label, seconds) = rest.split_once(' ').unwrap_or((rest, "8"));
            stats::start(label, seconds.parse().unwrap_or(8.0));
        }
        // drive stop | drive [forward] [jump] [attack] [use] [walk=FORWARD,SIDEWAYS] [aim=U,V]
        "drive" => {
            let message = (rest != "stop").then(|| {
                let mut m = input::Message::default();
                for word in rest.split_whitespace() {
                    match word {
                        "forward" => m.held[0] = true,
                        "jump" => m.held[1] = true,
                        "attack" => m.held[2] = true,
                        "use" => m.held[3] = true,
                        _ if word.starts_with("walk=") => m.walk = pair(&word[5..]),
                        _ => m.aim = word.strip_prefix("aim=").and_then(pair),
                    }
                }
                m
            });
            input::drive(message);
        }
        _ => say!("unknown command {name}"),
    }
}
