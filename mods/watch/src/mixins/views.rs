// The camera of the watch: at the player's eye, 70 degrees high; 240 x 240, or 508 x 240 wide. Nothing is pushed while off.
fn watch_views(views: &mut WorldViews<'_>) {
    if let Some((eye, yaw, pitch, size)) = mod_horizon_watch::view_request() {
        let _ = views.push(WorldView::new(mod_horizon_watch::VIEW_ID, ::glam::DVec3::from_array(eye), yaw, pitch, 70.0, size));
    }
}
