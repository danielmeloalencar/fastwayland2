use std::{
    error::Error,
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    time::Duration,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        input::ButtonState,
        renderer::{
            damage::OutputDamageTracker,
            element::surface::WaylandSurfaceRenderElement,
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

use crate::{CalloopData, Compositor};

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
                            match smithay::desktop::space::render_output::<
                                _,
                                WaylandSurfaceRenderElement<GlesRenderer>,
                                _,
                                _,
                            >(
                                &output,
                                renderer,
                                &mut framebuffer,
                                1.0,
                                0,
                                [&state.space],
                                &[],
                                &mut damage_tracker,
                                [0.1, 0.1, 0.1, 1.0],
                            ) {
                                Ok(_) => {
                                    redraws += 1;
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
                                }
                                Err(error) => {
                                    tracing::error!(?error, "falha ao renderizar saída winit");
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
    path: &std::path::Path,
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
