//! Offscreen GPU diagnostic capture; never used by the interactive frame loop.
use crate::renderer::Renderer;
use anyhow::Result;
use std::{io::Write, time::Duration};
use strata_native::simulation::Simulation;

pub fn read_frame(gpu: &mut Renderer, sim: &mut Simulation, aim: [f32; 2]) -> Result<Vec<u8>> {
    read_frame_at(gpu, sim, aim, 1.0)
}
pub fn read_frame_at(
    gpu: &mut Renderer,
    sim: &mut Simulation,
    aim: [f32; 2],
    seconds: f32,
) -> Result<Vec<u8>> {
    let (w, h) = (gpu.config.width, gpu.config.height);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("diagnostic frame"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: gpu.config.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    gpu.surface_relief.environment.expedite_diagnostic();
    gpu.prepare_with_environment(sim, aim, seconds)?;
    // A screenshot compares a complete frame, not a transient worker fallback.
    // This wait is confined to the offscreen diagnostics; game rendering stays asynchronous.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !gpu.surface_relief.environment.settled {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "environment capture timeout"
        );
        std::thread::sleep(Duration::from_millis(2));
        gpu.surface_relief.environment.expedite_diagnostic();
        gpu.prepare(sim, aim, seconds)?;
    }
    let command = gpu.draw(&target.create_view(&Default::default()));
    gpu.submit(command);
    let stride = (w * 4).div_ceil(256) * 256;
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diagnostic pixels"),
        size: stride as u64 * h as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    rx.recv()??;
    let mapped = read.slice(..).get_mapped_range()?;
    let mut pixels = Vec::with_capacity((w * h * 3) as usize);
    let bgra = gpu.config.format == wgpu::TextureFormat::Bgra8UnormSrgb;
    for row in mapped.chunks(stride as usize) {
        for rgba in row[..(w * 4) as usize].as_chunks::<4>().0 {
            if bgra {
                pixels.extend_from_slice(&[rgba[2], rgba[1], rgba[0]]);
            } else {
                pixels.extend_from_slice(&rgba[..3]);
            }
        }
    }
    drop(mapped);
    read.unmap();
    Ok(pixels)
}
pub fn write_ppm(path: &str, w: u32, h: u32, pixels: &[u8]) -> Result<()> {
    let mut file = std::fs::File::create(path)?;
    write!(file, "P6\n{w} {h}\n255\n")?;
    file.write_all(pixels)?;
    Ok(())
}
pub fn read_storage(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::Buffer,
    size: u64,
) -> Result<Vec<u8>> {
    read_storage_range(device, queue, source, 0, size)
}
pub fn read_storage_range(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::Buffer,
    offset: u64,
    size: u64,
) -> Result<Vec<u8>> {
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diagnostic storage readback"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, offset, &read, 0, size);
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    rx.recv()??;
    let data = read.slice(..).get_mapped_range()?.to_vec();
    read.unmap();
    Ok(data)
}
