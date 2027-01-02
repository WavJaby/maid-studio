// Copies the view's picture into a mapped buffer of a small ring. Mapped after the frame's submit, taken when the GPU is done: no wait.
// The wgpu types stay here (the mod crate has no wgpu); buffers cross as Box<dyn Any>.
fn watch_drawn(view: &mut WorldViewDrawn<'_>) {
    if view.id != mod_wristcraft::VIEW_ID {
        return;
    }
    let Some(shot) = mod_wristcraft::begin_shot() else {
        return;
    };
    let (kind, pixel) = match view.color_format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => (0u8, 4u32),
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => (1, 4),
        wgpu::TextureFormat::Rgb10a2Unorm => (2, 4),
        wgpu::TextureFormat::Rgba16Float => (3, 8),
        other => {
            mod_wristcraft::unreadable(::std::format!("{other:?}"));
            return;
        }
    };
    mod_wristcraft::format(::std::format!("{:?}", view.color_format));
    let [width, height] = view.size;
    let stride = (width * pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let size = u64::from(stride * height);
    let buffer = mod_wristcraft::free_buffer()
        .and_then(|b| b.downcast::<wgpu::Buffer>().ok())
        .filter(|b| b.size() == size)
        .map_or_else(
            || {
                view.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("watch readback"),
                    size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            },
            |b| *b,
        );
    view.encoder.copy_texture_to_buffer(
        view.color.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
        },
        view.color.size(),
    );
    let device = view.device.clone();
    mod_wristcraft::set_poll(::std::boxed::Box::new(move || {
        let _ = device.poll(wgpu::PollType::Poll);
    }));
    mod_wristcraft::after_submit(::std::boxed::Box::new(move || {
        let held = buffer.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            if result.is_ok()
                && let Ok(range) = held.slice(..).get_mapped_range()
            {
                let data = range.to_vec();
                ::core::mem::drop(range);
                held.unmap();
                mod_wristcraft::arrived(shot, data, [width, height], stride, kind);
            }
            mod_wristcraft::end_shot(::std::boxed::Box::new(held));
        });
    }));
}
