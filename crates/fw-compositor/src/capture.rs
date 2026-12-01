//! Captura de quadros opt-in para evidência visual (winit e DRM).
//!
//! Contrato único: `FW_COMPOSITOR_CAPTURE_SERIES=<diretório>` grava um PPM a
//! cada `FW_COMPOSITOR_CAPTURE_SERIES_EVERY` redraws (padrão 6), até
//! `FW_COMPOSITOR_CAPTURE_SERIES_MAX` quadros (padrão 200). No DRM os mesmos
//! elementos do scanout são desenhados num offscreen e lidos de volta — o
//! buffer apresentado não é tocado. Sem a variável, nada muda nos backends.

use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::RenderElement,
            gles::{GlesRenderer, GlesTarget, GlesTexture},
            Bind, ExportMem, Frame, Offscreen, Renderer,
        },
    },
    utils::{Buffer as BufferCoord, Physical, Rectangle, Size, Transform},
};

pub struct CaptureSeries {
    pub directory: PathBuf,
    pub every: u64,
    pub max: u64,
    pub captured: u64,
}

impl CaptureSeries {
    pub fn from_env() -> Result<Option<Self>, Box<dyn Error>> {
        let Some(directory) = std::env::var_os("FW_COMPOSITOR_CAPTURE_SERIES") else {
            return Ok(None);
        };
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory)?;
        let every = std::env::var("FW_COMPOSITOR_CAPTURE_SERIES_EVERY")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(6);
        let max = std::env::var("FW_COMPOSITOR_CAPTURE_SERIES_MAX")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(200);
        Ok(Some(Self {
            directory,
            every: every.max(1),
            max,
            captured: 0,
        }))
    }

    pub fn filename(&self, redraws: u64) -> String {
        format!("series-{:04}-r{redraws}.ppm", self.captured)
    }
}

/// Desenha a mesma lista de elementos do output num offscreen e grava o PPM.
/// A referência (GPL, apenas comportamento) usa o mesmo desenho: "what lands
/// here is what landed on screen". Reescrito para o nosso renderer.
pub fn capture_elements<E>(
    renderer: &mut GlesRenderer,
    elements: &[E],
    size: Size<i32, Physical>,
    clear: [f32; 4],
    path: &Path,
) -> Result<(), Box<dyn Error>>
where
    E: RenderElement<GlesRenderer>,
{
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let buffer_size: Size<i32, BufferCoord> = (size.w, size.h).into();
    let mut target =
        Offscreen::<GlesTexture>::create_buffer(renderer, Fourcc::Abgr8888, buffer_size)?;
    let mut tracker = OutputDamageTracker::new(size, 1.0, Transform::Normal);
    let mut framebuffer = renderer.bind(&mut target)?;
    tracker.render_output(renderer, &mut framebuffer, 0, elements, clear)?;
    capture_frame(renderer, &mut framebuffer, buffer_size, path)
}

pub fn capture_frame(
    renderer: &mut GlesRenderer,
    framebuffer: &mut GlesTarget<'_>,
    size: Size<i32, BufferCoord>,
    path: &Path,
) -> Result<(), Box<dyn Error>> {
    let mapping =
        renderer.copy_framebuffer(framebuffer, Rectangle::from_size(size), Fourcc::Abgr8888)?;
    let pixels = renderer.map_texture(&mapping)?;
    let mut writer = BufWriter::new(File::create(path)?);
    writeln!(writer, "P6\n{} {}\n255", size.w, size.h)?;
    for row in (0..size.h).rev() {
        let start = row as usize * size.w as usize * 4;
        let end = start + size.w as usize * 4;
        for pixel in pixels[start..end].chunks_exact(4) {
            writer.write_all(&pixel[..3])?;
        }
    }
    writer.flush()?;
    let _sync = renderer
        .render(framebuffer, (size.w, size.h).into(), Transform::Normal)?
        .finish()?;
    tracing::info!(path = %path.display(), "quadro capturado");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::CaptureSeries;
    use std::path::PathBuf;

    #[test]
    fn series_disabled_without_env() {
        // Nenhum teste do workspace define FW_COMPOSITOR_CAPTURE_SERIES.
        assert!(CaptureSeries::from_env().ok().flatten().is_none());
    }

    #[test]
    fn filename_keeps_capture_and_redraw_numbers() {
        let series = CaptureSeries {
            directory: PathBuf::from("/tmp/fw-capture-test"),
            every: 6,
            max: 200,
            captured: 3,
        };
        assert_eq!(series.filename(18), "series-0003-r18.ppm");
    }
}
