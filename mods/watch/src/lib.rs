//! HorizonWatch: Minecraft on a watch. The game shows the watch the faces around the player and takes its walking, looking and touching.
/// Not `eprintln!`: it panics once the launcher holding the other end of the pipe is closed, and that ends the game.
macro_rules! say {
    ($($a:tt)*) => {{
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("[watch] {}\n", format_args!($($a)*)));
    }};
}

mod aim;
#[cfg(watch_probe)]
mod blocks;
mod camera;
pub mod faces;
mod input;
mod jpeg;
mod lead;
mod link;
mod local;
#[cfg(watch_probe)]
mod png;
#[cfg(watch_probe)]
mod probe;
mod route;
pub mod scene;
mod session;
pub mod set;
pub mod shapes;
#[cfg(watch_probe)]
mod standin;
#[cfg(watch_probe)]
mod stats;
pub mod textures;
mod wire;
mod world;

// public: the mixin helpers call them from inside the game
#[cfg(watch_probe)]
pub use camera::view_clip;
pub use camera::{Shot, VIEW_ID, after_submit, arrived, begin_shot, end_shot, format, free_buffer, set_poll, unreadable, view_request};
pub use scene::Quad;
pub use world::{quads, wants_quads};

use mod_api::{self, *};
use std::path::PathBuf;

#[derive(Default)]
struct HorizonWatch;

#[mod_api::horizon_mod]
impl Hooks for HorizonWatch {
    fn register(&self, registrar: &mut dyn Registrar, context: &RegistrationContext) {
        match context.instance_dir() {
            Ok(InstanceDirectory::Windows(units)) => {
                use std::os::windows::ffi::OsStringExt;
                let game = PathBuf::from(std::ffi::OsString::from_wide(units));
                #[cfg(watch_probe)]
                let _ = probe::CONTROL.set(game.join("watch-probe.txt"));
                link::folder(game);
            }
            _ => say!("no game folder: no access file, no link"),
        }
        let permission = SettingSpec::toggle(link::REMOTE, "Let the watch play", false).tooltip("The watch may move this character whenever a world is open. Kept until turned off here or by the key.");
        let limit = faces::LIMIT as f64;
        let solid = SettingSpec::range(link::SOLID, "Solid far leaves above (faces)", 300.0, limit, 100.0, limit).tooltip("Far leaves turn solid to stay within this. A lower number draws faster on the watch and keeps the holes only in nearer leaves.");
        let faces = SettingSpec::range(link::FACES, "Faces per set", 300.0, limit, 100.0, limit).tooltip("A lower number draws faster on the watch and shows less far.");
        let quality = SettingSpec::range(link::QUALITY, "Sky picture quality", 50.0, 95.0, 5.0, f64::from(link::QUALITY_DEFAULT)).tooltip("JPEG quality of the far pictures on the watch.");
        let rate = SettingSpec::range(link::CUBE_RATE, "Sky faces a second", 1.0, 10.0, 1.0, f64::from(session::FACES_A_SECOND)).tooltip("Far pictures sent to the watch each second at most, while walking.");
        let auto = SettingSpec::toggle(link::LEAD_AUTO, "Sky picture ahead: automatic", true).tooltip("While walking, the far pictures are drawn from where you will be when they show on the watch, by the delay measured.");
        let lead = SettingSpec::range(link::LEAD, "Sky picture ahead (seconds)", 0.0, 1.0, 0.05, lead::LEAD).tooltip("Used while automatic is off. 0 turns it off.");
        for setting in [permission, solid, faces, quality, rate, auto, lead] {
            if let Err(e) = registrar.register_setting(setting) {
                say!("setting: {e}");
            }
        }
        registrar.register_key_mapping(KeyRegistration::new(link::KEY, "key.keyboard.end").label("End the watch's control").context(KeyConflictContext::InGame));
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, _: &mut RenderFramePreEvent) {
        #[cfg(watch_probe)]
        probe::watchdog(host);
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
        #[cfg(watch_probe)]
        stats::frame();
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        let Some(line) = link::sign(host) else { return };
        let width = event.batch.text_width(&line);
        let left = (event.batch.size()[0] - width) / 2.0;
        event.batch.fill([left - 4.0, 2.0, width + 8.0, 13.0], if link::running() { 0xc0a0_2020 } else { 0x8000_0000 });
        event.batch.text(&line, [left, 5.0], 0xffff_ffff, true);
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        link::before(host);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        #[cfg(watch_probe)]
        probe::tick(host);
        link::after(host);
    }

    fn websocket_event(&self, _: &mut dyn ClientHost, event: &mut WebsocketEventEvent<'_>) {
        link::event(event.ticket.0, event.event);
    }

    fn client_player_logging_out(&self, host: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        input::release(host);
        link::left();
        world::leave();
    }

    fn screen_opening(&self, host: &dyn ClientHost, event: &mut ScreenOpeningEvent<'_>) -> Option<ScreenOpening> {
        link::keeps_playing(host, event.new.id).then_some(ScreenOpening::Cancel)
    }

    fn client_crosshair(&self, host: &mut dyn ClientHost, event: &mut ClientCrosshairEvent<'_>) {
        let Some(point) = input::aim() else { return };
        *event.target = aim::pick(host, point);
        #[cfg(watch_probe)]
        probe::picked(event.target.as_ref());
    }

    fn movement_input_v2(&self, _: &dyn ClientHost, event: &mut MovementInputV2Event) {
        if let Some(m) = input::movement() {
            [event.forward, event.strafe] = m.walk;
            event.jump |= m.jump;
            event.sneak |= m.sneak;
            event.sprint |= m.sprint;
        }
    }

    fn client_block_changed(&self, _: &dyn ClientHost, event: &mut ClientBlockChangedEvent<'_>) {
        #[cfg(watch_probe)]
        blocks::changed([event.pos.x, event.pos.y, event.pos.z], event.predicted);
        world::changed([event.pos.x, event.pos.y, event.pos.z]);
    }

    fn client_chunk_load(&self, _: &mut dyn ClientHost, event: &mut ClientChunkLoadEvent<'_>) {
        #[cfg(watch_probe)]
        blocks::client_load(event.chunk);
        world::loaded(event.chunk);
    }

    #[cfg(watch_probe)]
    fn client_chunk_unload(&self, _: &mut dyn ClientHost, _: &mut ClientChunkUnloadEvent<'_>) {
        blocks::client_unload();
    }

    #[cfg(watch_probe)]
    fn chunk_load(&self, _: &mut dyn ServerHost, _: &mut ChunkLoadEvent<'_>) {
        blocks::server_load();
    }
}
