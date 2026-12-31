// The camera of the watch: at the player's eye, 240 x 240, 70 degrees both ways. Nothing is pushed while off.
fn watch_views(views: &mut WorldViews<'_>) {
    if let Some((eye, yaw, pitch)) = mod_horizon_watch::view_request() {
        let _ = views.push(WorldView::new(mod_horizon_watch::VIEW_ID, ::glam::DVec3::from_array(eye), yaw, pitch, 70.0, [240, 240]));
    }
}
