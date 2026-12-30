//! STAR/PORT's egui-wgpu renderer. Pack changed rows into a single render
//! pass per pane and read back once for FLUX's retained workspace compositor.
use anyhow::{Result, ensure};
use egui_wgpu::{Renderer, ScreenDescriptor, wgpu};
use std::{sync::mpsc, time::Duration};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub(super) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    target: Option<(wgpu::Texture, wgpu::Buffer)>,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
        let renderer = Renderer::new(&device, FORMAT, Default::default());
        if std::env::var_os("STAR_GRAPHICS_FONT_DEBUG").is_some() {
            eprintln!("STAR/PORT egui-wgpu adapter: {}", adapter.get_info().name);
        }
        Ok(Self {
            device,
            queue,
            renderer,
            target: None,
        })
    }

    pub fn upload(&mut self, id: egui::TextureId, image: &egui::epaint::ImageDelta) {
        self.renderer
            .update_texture(&self.device, &self.queue, id, image);
    }

    pub fn draw(
        &mut self,
        jobs: &[egui::ClippedPrimitive],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let limit = self.device.limits().max_texture_dimension_2d;
        ensure!(
            width <= limit && height <= limit,
            "Terminal surface exceeds GPU limits"
        );
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self
            .target
            .as_ref()
            .is_none_or(|(t, _)| t.width() != width || t.height() < height)
        {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("STAR/PORT cells"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("FLUX terminal rows"),
                size: u64::from(stride) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.target = Some((texture, buffer));
        }
        let (texture, buffer) = self.target.as_ref().unwrap();
        let view = texture.create_view(&Default::default());
        let screen = ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: 1.,
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let commands =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 22. / 255.,
                                g: 24. / 255.,
                                b: 26. / 255.,
                                a: 1.,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            pass.set_viewport(0., 0., width as f32, height as f32, 0., 1.);
            self.renderer.render(&mut pass, jobs, &screen);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            extent,
        );
        let index = self
            .queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        let slice = buffer.slice(..u64::from(stride) * u64::from(height));
        let (tx, rx) = mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(10)),
        })?;
        rx.recv_timeout(Duration::from_secs(1))??;
        let data = slice.get_mapped_range()?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for line in data.chunks_exact(stride as usize) {
            pixels.extend_from_slice(&line[..width as usize * 4]);
        }
        drop(data);
        buffer.unmap();
        Ok(pixels)
    }
}
