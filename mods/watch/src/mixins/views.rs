// The camera of the watch: at the player's eye, square: 240 px and 70 degrees, or a face of the far cube. Nothing is pushed while off.
fn watch_views(views: &mut WorldViews<'_>) {
    if let Some((eye, yaw, pitch, fov, side)) = mod_horizon_watch::view_request() {
        let _ = views.push(WorldView::new(mod_horizon_watch::VIEW_ID, ::glam::DVec3::from_array(eye), yaw, pitch, fov, [side, side]));
    }
}
