use std::{
    error::Error,
    fs::{File, OpenOptions},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        input::ButtonState,
        renderer::{
            damage::OutputDamageTracker,
            gles::{GlesRenderer, GlesTarget},
            ExportMem, Frame, Renderer,
        },
        winit::{self, WinitEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        timer::{TimeoutAction, Timer},
        EventLoop,
    },
    utils::{Rectangle, Transform},
};

use crate::{geometry::GeometryApplied, CalloopData, Compositor};

struct Capture {
    path: PathBuf,
    frame: u64,
}

impl Capture {
    fn from_env() -> Option<Self> {
        let path = std::env::var_os("FW_COMPOSITOR_CAPTURE")?;
        let frame = std::env::var("FW_COMPOSITOR_CAPTURE_FRAME")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(180);
        Some(Self {
            path: PathBuf::from(path),
            frame,
        })
    }
}

/// Captura depuradora de uma sequência arbitrária de quadros (evidência
/// visual de arrasto/fantasma/cantos), independente das transações de
/// geometria. Ativada por `FW_COMPOSITOR_CAPTURE_SERIES=<diretório>`; grava um
/// PPM a cada `FW_COMPOSITOR_CAPTURE_SERIES_EVERY` redraws (padrão 6), até
/// `FW_COMPOSITOR_CAPTURE_SERIES_MAX` quadros (padrão 200).
struct CaptureSeries {
    directory: PathBuf,
    every: u64,
    max: u64,
    captured: u64,
}

impl CaptureSeries {
    fn from_env() -> Result<Option<Self>, Box<dyn Error>> {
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
}

struct CaptureSequence {
    directory: PathBuf,
    target_serial: u64,
    captured: u64,
    finished: bool,
    manifest: BufWriter<File>,
}

impl CaptureSequence {
    fn from_env() -> Result<Option<Self>, Box<dyn Error>> {
        let Some(directory) = std::env::var_os("FW_COMPOSITOR_CAPTURE_SEQUENCE") else {
            return Ok(None);
        };
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory)?;
        let target_serial = std::env::var("FW_COMPOSITOR_CAPTURE_SEQUENCE_COUNT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(120);
        let manifest = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(directory.join("frames.csv"))?;
        let mut manifest = BufWriter::new(manifest);
        writeln!(
            manifest,
            "frame,redraw,serial,x,y,width,height,request_to_apply_us,ack_to_apply_us"
        )?;
        manifest.flush()?;
        Ok(Some(Self {
            directory,
            target_serial,
            captured: 0,
            finished: false,
            manifest,
        }))
    }

    fn capture(
        &mut self,
        renderer: &mut GlesRenderer,
        framebuffer: &mut GlesTarget<'_>,
        size: smithay::utils::Size<i32, smithay::utils::Buffer>,
        redraw: u64,
        applied: &GeometryApplied,
    ) -> Result<(), Box<dyn Error>> {
        if self.finished {
            return Ok(());
        }
        self.captured += 1;
        let path = self
            .directory
            .join(format!("frame-{:04}.ppm", self.captured));
        capture_frame(renderer, framebuffer, size, &path)?;
        writeln!(
            self.manifest,
            "{},{redraw},{},{},{},{},{},{},{}",
            self.captured,
            applied.serial,
            applied.rect.x,
            applied.rect.y,
            applied.rect.width,
            applied.rect.height,
            applied.request_to_apply_us,
            applied.ack_to_apply_us
        )?;
        self.manifest.flush()?;
        if applied.serial >= self.target_serial {
            self.finished = true;
            tracing::info!(frames = self.captured, "sequência de captura concluída");
        }
        Ok(())
    }
}

pub fn init_winit(
    event_loop: &mut EventLoop<CalloopData>,
    data: &mut CalloopData,
) -> Result<(), Box<dyn Error>> {
    let (mut backend, winit) = winit::init()?;
    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    let output = Output::new(
        "winit".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "fast-wayland".into(),
            model: "Winit".into(),
        },
    );
    let _global = output.create_global::<Compositor>(&data.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    data.state.space.map_output(&output, (0, 0));
    let mut damage_tracker = OutputDamageTracker::from_output(&output);
    let capture = Capture::from_env();
    let mut capture_series = CaptureSeries::from_env()?;
    let mut capture_sequence = CaptureSequence::from_env()?;
    let mut redraws = 0_u64;

    event_loop
        .handle()
        .insert_source(winit, move |event, _, data| {
            let state = &mut data.state;
            match event {
                WinitEvent::Resized { size, .. } => {
                    output.change_current_state(
                        Some(Mode {
                            size,
                            refresh: 60_000,
                        }),
                        None,
                        None,
                        None,
                    );
                }
                WinitEvent::Input(event) => state.process_input_event(event),
                WinitEvent::Redraw => {
                    let damage = Rectangle::from_size(backend.window_size());
                    let capture_size = (damage.size.w, damage.size.h).into();
                    match backend.bind() {
                        Ok((renderer, mut framebuffer)) => {
                            match crate::scene::build_elements_for_output(state, renderer, &output)
                            {
                                Ok(elements) => {
                                    match damage_tracker.render_output(
                                        renderer,
                                        &mut framebuffer,
                                        0,
                                        &elements,
                                        [0.1, 0.1, 0.1, 1.0],
                                    ) {
                                        Ok(_) => {
                                            redraws += 1;
                                            if let Some(series) = capture_series.as_mut() {
                                                if redraws % series.every == 0
                                                    && series.captured < series.max
                                                {
                                                    series.captured += 1;
                                                    let path = series.directory.join(format!(
                                                        "series-{:04}-r{redraws}.ppm",
                                                        series.captured
                                                    ));
                                                    if let Err(error) = capture_frame(
                                                        renderer,
                                                        &mut framebuffer,
                                                        capture_size,
                                                        &path,
                                                    ) {
                                                        tracing::error!(%error, "falha ao capturar série");
                                                    }
                                                }
                                            }
                                            if capture
                                                .as_ref()
                                                .is_some_and(|capture| capture.frame == redraws)
                                            {
                                                if let Some(capture) = &capture {
                                                    if let Err(error) = capture_frame(
                                                        renderer,
                                                        &mut framebuffer,
                                                        capture_size,
                                                        &capture.path,
                                                    ) {
                                                        tracing::error!(%error, "falha ao capturar quadro");
                                                    }
                                                }
                                            }
                                            if let (Some(sequence), Some(applied)) = (
                                                capture_sequence.as_mut(),
                                                state.geometry.last_applied.as_ref(),
                                            ) {
                                                if let Err(error) = sequence.capture(
                                                    renderer,
                                                    &mut framebuffer,
                                                    capture_size,
                                                    redraws,
                                                    applied,
                                                ) {
                                                    tracing::error!(%error, "falha ao capturar sequência");
                                                    state.loop_signal.stop();
                                                }
                                            }
                                        }
                                        Err(error) => {
                                            tracing::error!(?error, "falha ao renderizar saída winit");
                                        }
                                    }
                                }
                                Err(error) => {
                                    tracing::error!(%error, "falha ao montar a cena winit");
                                }
                            }
                        }
                        Err(error) => {
                            tracing::error!(?error, "falha ao vincular framebuffer winit")
                        }
                    }
                    if let Err(error) = backend.submit(Some(&[damage])) {
                        tracing::error!(?error, "falha ao apresentar quadro winit");
                    }

                    state.space.elements().for_each(|window| {
                        window.send_frame(
                            &output,
                            state.start_time.elapsed(),
                            Some(Duration::ZERO),
                            |_, _| Some(output.clone()),
                        );
                    });
                    state.space.refresh();
                    state.popups.cleanup();
                    if let Err(error) = data.display_handle.flush_clients() {
                        tracing::error!(%error, "falha ao enviar eventos Wayland");
                    }
                    backend.window().request_redraw();
                }
                WinitEvent::CloseRequested => state.loop_signal.stop(),
                _ => {}
            }
        })?;
    init_pointer_test(event_loop)?;
    Ok(())
}

fn init_pointer_test(event_loop: &mut EventLoop<CalloopData>) -> Result<(), Box<dyn Error>> {
    if std::env::var_os("FW_COMPOSITOR_POINTER_TEST").is_none() {
        return Ok(());
    }
    let steps = [
        (800.0, 550.0, "C"),
        (600.0, 300.0, "B"),
        (150.0, 170.0, "A"),
        (1000.0, 100.0, "overlay"),
    ];
    for (index, (x, y, label)) in steps.into_iter().enumerate() {
        let timer = Timer::from_duration(Duration::from_secs(8 + index as u64));
        event_loop
            .handle()
            .insert_source(timer, move |_, _, data| {
                let time = data.state.start_time.elapsed().as_millis() as u32;
                data.state.pointer_motion((x, y).into(), time);
                data.state
                    .pointer_button(0x110, ButtonState::Pressed, time + 1);
                data.state
                    .pointer_button(0x110, ButtonState::Released, time + 2);
                tracing::info!(label, "passo do teste de ponteiro executado");
                TimeoutAction::Drop
            })?;
    }
    Ok(())
}

fn capture_frame(
    renderer: &mut GlesRenderer,
    framebuffer: &mut GlesTarget<'_>,
    size: smithay::utils::Size<i32, smithay::utils::Buffer>,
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
