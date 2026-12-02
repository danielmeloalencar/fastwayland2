//! Composição da ADR-007 em uma única lista front-to-back.
//!
//! O buffer WebKit é recortado em regiões estáveis. O crop continua apontando
//! para os pixels já commitados; somente o destino é relocado quando o cliente
//! se move. O mesmo construtor alimenta winit e DRM.

use std::{collections::HashSet, error::Error};

use fw_ipc::messages::{Event, GrabKind, GrabPhase, Point as WirePoint, Rect, ShellRegionKind};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                render_elements,
                surface::{WaylandSurfaceRenderElement, WaylandSurfaceTexture},
                utils::{CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement},
                AsRenderElements, Element, Id, Kind, RenderElement,
            },
            gles::{GlesError, GlesFrame, GlesRenderer},
            utils::{CommitCounter, DamageSet, OpaqueRegions},
            ExportMem, Renderer, Texture,
        },
    },
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::wayland_server::Resource,
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::compositor::with_states,
};

use crate::Compositor;

type ClientElement = WaylandSurfaceRenderElement<GlesRenderer>;
type CroppedShellElement = CropRenderElement<ClientElement>;
type RelocatedShellElement = RelocateRenderElement<RescaleRenderElement<CroppedShellElement>>;
type ShellElement = RegionRenderElement<BandedElement<RelocatedShellElement>>;
type MirrorElement =
    RegionRenderElement<BandedElement<RelocateRenderElement<RescaleRenderElement<ClientElement>>>>;
type GrabShellSource = MemoryRenderBufferRenderElement<GlesRenderer>;
type GrabShellElement = RegionRenderElement<
    BandedElement<RelocateRenderElement<RescaleRenderElement<CropRenderElement<GrabShellSource>>>>,
>;
// Cursor dado por uma superfície do cliente (`wl_pointer.set_cursor`/`wp_cursor`):
// sem recorte nem reescala, só movido para o destino com o hotspot.
type CursorSurfaceElement = RegionRenderElement<RelocateRenderElement<ClientElement>>;

/// Um elemento desenhado por faixas horizontais, sem copiar o buffer e sem
/// duplicar IDs no damage tracker: o renderer continua vendo um elemento.
struct BandedElement<E> {
    inner: E,
    scale: Scale<f64>,
    bands: Vec<Rectangle<i32, Physical>>,
}

impl<E: Element> Element for BandedElement<E> {
    fn id(&self) -> &Id {
        self.inner.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn src(&self) -> Rectangle<f64, smithay::utils::Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        // Inalterado: o damage continua cobrindo o retângulo inteiro. Um canto
        // reportado como danificado e não pintado é um canto que o tracker
        // deixa o que está atrás repintar — exatamente o que deve acontecer ali.
        self.inner.damage_since(scale, commit)
    }

    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        // Só o que é opaco no elemento *e* dentro das faixas realmente
        // pintadas. Declarar o canto inteiro opaco quando ele nunca é pintado
        // deixaria o que está atrás podado pelo tracker e o canto mostraria a
        // cor de limpeza (escuro) em vez do papel de parede ou da janela abaixo.
        let origin = self.inner.geometry(scale).loc;
        self.inner
            .opaque_regions(scale)
            .into_iter()
            .flat_map(|rect| {
                let mut absolute = rect;
                absolute.loc += origin;
                self.bands.iter().filter_map(move |band| {
                    let mut hit = absolute.intersection(*band)?;
                    hit.loc -= origin;
                    Some(hit)
                })
            })
            .filter(|rect| !rect.is_empty())
            .collect()
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<E> RenderElement<GlesRenderer> for BandedElement<E>
where
    E: RenderElement<GlesRenderer>,
{
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        _src: Rectangle<f64, smithay::utils::Buffer>,
        _dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        let origin = self.inner.geometry(self.scale).loc;
        for band in &self.bands {
            let Some(crop) = CropRenderElement::from_element(&self.inner, self.scale, *band) else {
                continue;
            };
            // O renderer entrega damage relativo à geometria do elemento
            // interno. Cada faixa recebe o mesmo retângulo convertido para o
            // origem do próprio destino (que pode ser menor que a faixa quando
            // o conteúdo tem letterbox, como no preview).
            let dst = crop.geometry(self.scale);
            let damage = damage_for_dst(damage, origin, dst);
            crop.draw(frame, crop.src(), dst, &damage, &[])?;
        }
        Ok(())
    }
}

/// Elemento com identidade própria para o damage tracker. Cada região do shell
/// precisa de um id distinto, embora todas venham da mesma superfície WebKit.
pub struct RegionRenderElement<E> {
    id: Id,
    inner: E,
}

impl<E: Element> Element for RegionRenderElement<E> {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn src(&self) -> Rectangle<f64, smithay::utils::Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }

    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.inner.opaque_regions(scale)
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<R, E> RenderElement<R> for RegionRenderElement<E>
where
    R: Renderer,
    E: RenderElement<R>,
{
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, smithay::utils::Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        self.inner.draw(frame, src, dst, damage, opaque_regions)
    }
}

render_elements! {
    pub FwRenderElement<=GlesRenderer>;
    Client=ClientElement,
    Shell=ShellElement,
    GrabShell=GrabShellElement,
    Mirror=MirrorElement,
    RoundedClient=BandedElement<ClientElement>,
    Cursor=CursorSurfaceElement,
}

fn logical_rect(rect: Rect) -> Rectangle<i32, Logical> {
    Rectangle::new(
        (rect.x.round() as i32, rect.y.round() as i32).into(),
        (rect.width.round() as i32, rect.height.round() as i32).into(),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CornerMask {
    top_left: bool,
    top_right: bool,
    bottom_left: bool,
    bottom_right: bool,
}

/// Faixas horizontais de um retângulo arredondado. Cada faixa vira um crop do
/// elemento original: assim a transformação do buffer, o damage e as regiões
/// opacas continuam sendo calculados pela Smithay, inclusive em DRM.
///
/// `within == false` usa o piso do círculo (cliente/mirror: cobre o pixel da
/// borda). `within == true` usa o teto (peça do próprio shell: fica estritamente
/// dentro do arco e não copia o papel de parede que está atrás do canto
/// transparente para cima de outra janela).
fn rounded_bands(
    rect: Rectangle<i32, Physical>,
    radius: i32,
    corners: CornerMask,
    within: bool,
) -> Vec<Rectangle<i32, Physical>> {
    let radius = radius.max(0).min(rect.size.w / 2).min(rect.size.h / 2);
    if radius == 0 || corners == CornerMask::default() || rect.is_empty() {
        return vec![rect];
    }
    let inset = |row: i32| {
        let radius = f64::from(radius);
        let distance = radius - (f64::from(row) + 0.5);
        let chord = (radius * radius - distance * distance).max(0.0).sqrt();
        let inset = radius - chord;
        let inset = if within { inset.ceil() } else { inset.floor() } as i32;
        inset.clamp(0, radius as i32)
    };
    let mut result: Vec<Rectangle<i32, Physical>> = Vec::new();
    let mut push = |row: i32, height: i32, left: i32, right: i32| {
        if height <= 0 || left + right >= rect.size.w {
            return;
        }
        let band = Rectangle::new(
            (rect.loc.x + left, rect.loc.y + row).into(),
            (rect.size.w - left - right, height).into(),
        );
        if let Some(previous) = result.last_mut() {
            if previous.loc.x == band.loc.x
                && previous.size.w == band.size.w
                && previous.loc.y + previous.size.h == band.loc.y
            {
                previous.size.h += band.size.h;
                return;
            }
        }
        result.push(band);
    };
    for row in 0..radius {
        let inset = inset(row);
        push(
            row,
            1,
            if corners.top_left { inset } else { 0 },
            if corners.top_right { inset } else { 0 },
        );
    }
    push(radius, rect.size.h - radius * 2, 0, 0);
    for row in 0..radius {
        // A curva inferior é medida a partir da borda de baixo: a última
        // linha do retângulo precisa do maior inset (espelho exato do topo).
        // Medir do topo da faixa deixaria o canto de baixo reto e copiaria o
        // pixel transparente do buffer (papel de parede) para fora do arco.
        let inset = inset(radius - 1 - row);
        push(
            rect.size.h - radius + row,
            1,
            if corners.bottom_left { inset } else { 0 },
            if corners.bottom_right { inset } else { 0 },
        );
    }
    result
}

/// Converte damage relativo à origem do elemento para o espaço de destino de
/// uma faixa (que pode ser menor que a faixa quando há letterbox no preview).
fn damage_for_dst(
    damage: &[Rectangle<i32, Physical>],
    origin: Point<i32, Physical>,
    dst: Rectangle<i32, Physical>,
) -> Vec<Rectangle<i32, Physical>> {
    damage
        .iter()
        .filter_map(|rect| {
            let mut absolute = *rect;
            absolute.loc += origin;
            let mut hit = absolute.intersection(dst)?;
            hit.loc -= dst.loc;
            Some(hit)
        })
        .collect()
}

const ALL_CORNERS: CornerMask = CornerMask {
    top_left: true,
    top_right: true,
    bottom_left: true,
    bottom_right: true,
};

/// Empilha em `coverage` apenas o que a peça do shell **realmente pinta**: as
/// faixas arredondadas (dentro do arco, como o elemento é desenhado), ou o
/// retângulo inteiro quando não há raio. O fundo é recortado por `coverage`;
/// se o retângulo inteiro fosse subtraído, os vazados dos cantos arredondados
/// ficariam sem fundo e mostrariam a cor de limpeza (escuro) em vez do que está
/// atrás — papel de parede ou outra janela.
fn push_coverage(coverage: &mut Vec<Rect>, piece: Rect, radius: f64, corners: CornerMask) {
    if radius > 0.0 {
        for band in rounded_bands(
            logical_rect(piece).to_physical_precise_round(Scale::from(1.0)),
            radius.round() as i32,
            corners,
            true,
        ) {
            coverage.push(Rect {
                x: f64::from(band.loc.x),
                y: f64::from(band.loc.y),
                width: f64::from(band.size.w),
                height: f64::from(band.size.h),
            });
        }
    } else {
        coverage.push(piece);
    }
}

/// Quais cantos de `inner` tocam a borda externa de `outer`.
fn outer_corners(inner: Rect, outer: Rect) -> CornerMask {
    let left = inner.x <= outer.x;
    let right = inner.x + inner.width >= outer.x + outer.width;
    let top = inner.y <= outer.y;
    let bottom = inner.y + inner.height >= outer.y + outer.height;
    CornerMask {
        top_left: left && top,
        top_right: right && top,
        bottom_left: left && bottom,
        bottom_right: right && bottom,
    }
}

fn client_corner_mask(frame: Rect, surface: Rect) -> CornerMask {
    outer_corners(surface, frame)
}

fn subtract(rect: Rect, cutter: Rect) -> Vec<Rect> {
    let left = rect.x.max(cutter.x);
    let top = rect.y.max(cutter.y);
    let right = (rect.x + rect.width).min(cutter.x + cutter.width);
    let bottom = (rect.y + rect.height).min(cutter.y + cutter.height);
    if left >= right || top >= bottom {
        return vec![rect];
    }
    let mut result = Vec::new();
    if rect.y < top {
        result.push(Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: top - rect.y,
        });
    }
    if bottom < rect.y + rect.height {
        result.push(Rect {
            x: rect.x,
            y: bottom,
            width: rect.width,
            height: rect.y + rect.height - bottom,
        });
    }
    if rect.x < left {
        result.push(Rect {
            x: rect.x,
            y: top,
            width: left - rect.x,
            height: bottom - top,
        });
    }
    if right < rect.x + rect.width {
        result.push(Rect {
            x: right,
            y: top,
            width: rect.x + rect.width - right,
            height: bottom - top,
        });
    }
    result
}

fn shell_region_element(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
    key: &str,
    source: Rect,
    destination: Rect,
    shell_round: Option<(f64, CornerMask)>,
) -> Result<Option<ShellElement>, Box<dyn Error>> {
    let Some(surface) = state.shell_surface_for(&output.name()) else {
        return Ok(None);
    };
    let scale = Scale::from(output.current_scale().fractional_scale());
    let id = state
        .shell_region_ids
        .entry(key.to_string())
        .or_insert_with(Id::new)
        .clone();
    let base = with_states(&surface, |states| {
        WaylandSurfaceRenderElement::from_surface(
            renderer,
            &surface,
            states,
            Point::<f64, Physical>::from((0.0, 0.0)),
            1.0,
            Kind::Unspecified,
        )
    })?;
    let Some(base) = base else {
        return Ok(None);
    };
    let source_physical = logical_rect(source).to_physical_precise_round(scale);
    let Some(cropped) = CropRenderElement::from_element(base, scale, source_physical) else {
        return Ok(None);
    };
    let destination_physical = logical_rect(destination).to_physical_precise_round(scale);
    // Reescala o recorte do buffer WebKit vivo para o destino. No fluxo normal
    // origem==destino (fator 1). No resize o destino é a geometria alvo: entre
    // commits do WebKit o recorte estica para seguir o ponteiro; quando o shell
    // comita o novo tamanho, origem==destino e a decoração volta nítida (ao
    // vivo, qualquer layout/gradiente/vidro — princípio do domicile).
    let fit = if source_physical.size.w > 0 && source_physical.size.h > 0 {
        Scale::from((
            f64::from(destination_physical.size.w) / f64::from(source_physical.size.w),
            f64::from(destination_physical.size.h) / f64::from(source_physical.size.h),
        ))
    } else {
        Scale::from(1.0)
    };
    let rescaled = RescaleRenderElement::from_element(cropped, source_physical.loc, fit);
    let relocated =
        RelocateRenderElement::from_element(rescaled, destination_physical.loc, Relocate::Absolute);
    // Peças do próprio shell são desenhadas com o raio *por dentro* do arco:
    // fora do arco o buffer WebKit não é moldura, é o que a página deixou ver
    // atrás do canto transparente (papel de parede), e isso não pode ser
    // copiado para cima de outra janela.
    let bands = match shell_round {
        Some((radius, mask)) if radius > 0.0 => rounded_bands(
            destination_physical,
            (radius * scale.x).round() as i32,
            mask,
            true,
        ),
        _ => vec![destination_physical],
    };
    Ok(Some(RegionRenderElement {
        id,
        inner: BandedElement {
            inner: relocated,
            scale,
            bands,
        },
    }))
}

/// A cópia da moldura pertence ao output onde a janela está. Com dois outputs,
/// o primeiro a compor não pode consumir a pendência do outro: a página daquele
/// output não tem a região da janela, a origem do recorte sai `0×0` e nada é
/// desenhado durante o arrasto — a decoração some e mostra a cor de limpeza
/// (Gate G1: kate em DP-3 com a cópia consumida pelo output composto primeiro).
fn grab_pending_for(
    pending: &Option<(String, bool, String)>,
    output_name: &str,
) -> Option<(String, bool)> {
    pending
        .as_ref()
        .filter(|(_, _, owner)| owner == output_name)
        .map(|(window, from_grab, _)| (window.clone(), *from_grab))
}

/// Cursor do ponteiro, desenhado pelo compositor. Vai no índice 0 da lista:
/// a lista é front-to-back e o renderizador percorre de trás para frente, então
/// o primeiro item é o último a ser pintado — o ponteiro por cima de tudo.
///
/// `None` quando o ponteiro não está sobre este output, quando o cliente pediu
/// `Hidden` ou quando o tema XCursor não tem o ícone. No DRM não existe cursor
/// do sistema; no winit o cursor é do host, por isso o caller decide.
fn pointer_cursor_element(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
) -> Result<Option<FwRenderElement>, Box<dyn Error>> {
    let Some(pointer) = state.seat.get_pointer() else {
        return Ok(None);
    };
    let Some(output_geo) = state.space.output_geometry(output) else {
        return Ok(None);
    };
    let local = pointer.current_location() - output_geo.loc.to_f64();
    if local.x < 0.0
        || local.y < 0.0
        || local.x >= f64::from(output_geo.size.w)
        || local.y >= f64::from(output_geo.size.h)
    {
        return Ok(None);
    }
    let scale = Scale::from(output.current_scale().fractional_scale());
    match state.cursor_image.clone() {
        CursorImageStatus::Hidden => Ok(None),
        CursorImageStatus::Named(icon) => {
            let Some(image) = state.cursor_theme.image_for(icon, scale.x) else {
                return Ok(None);
            };
            let buffer = image.buffer.clone();
            // O buffer do tema está em pixels físicos; as rectângulos daqui são
            // lógicos, por isso tudo é dividido pela escala do output.
            let width = f64::from(image.size.w) / scale.x;
            let height = f64::from(image.size.h) / scale.x;
            let destination = Rect {
                x: local.x - f64::from(image.hotspot.x) / scale.x,
                y: local.y - f64::from(image.hotspot.y) / scale.x,
                width,
                height,
            };
            let source = Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            };
            let element = memory_region_element(
                renderer,
                output,
                state.cursor_element_id.clone(),
                &buffer,
                source,
                destination,
                None,
            )?;
            Ok(element.map(FwRenderElement::GrabShell))
        }
        CursorImageStatus::Surface(surface) => {
            let base = with_states(&surface, |states| {
                WaylandSurfaceRenderElement::from_surface(
                    renderer,
                    &surface,
                    states,
                    Point::<f64, Physical>::from((0.0, 0.0)),
                    1.0,
                    Kind::Unspecified,
                )
            })?;
            let Some(base) = base else {
                return Ok(None);
            };
            let destination =
                (local - state.cursor_hotspot.to_f64()).to_physical_precise_round(scale);
            let relocated =
                RelocateRenderElement::from_element(base, destination, Relocate::Absolute);
            Ok(Some(FwRenderElement::Cursor(RegionRenderElement {
                id: state.cursor_element_id.clone(),
                inner: relocated,
            })))
        }
    }
}

/// Copia a página WebKit no início do grab, antes de o SDK esconder a moldura.
/// A cópia é feita da textura já commitada: nem o ponteiro nem o DOM precisam
/// esperar um novo commit para que a moldura continue visível durante o movimento.
pub fn capture_grab_shell(state: &mut Compositor, renderer: &mut GlesRenderer, output: &Output) {
    let output_name = output.name();
    let Some((window, from_grab)) = grab_pending_for(&state.grab_capture_pending, &output_name)
    else {
        return;
    };
    state.grab_capture_pending = None;
    // Congela a origem do crop nos retângulos publicados AGORA: durante o
    // resize o committed_regions anda com a geometria alvo, mas a cópia só
    // tem pixels até este tamanho.
    let published = state
        .shell_regions
        .get(&output.name())
        .cloned()
        .unwrap_or_default();
    let frame_source = published
        .iter()
        .find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(window.as_str())
                && !region.passthrough
        })
        .map(|region| region.rect)
        .unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        });
    let surface_source = published
        .iter()
        .find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(window.as_str())
                && region.passthrough
        })
        .map(|region| region.rect)
        .unwrap_or(frame_source);
    let resize = state
        .resize_capture
        .as_ref()
        .filter(|capture| {
            capture.window == window
                && capture.output == output.name()
                && capture.stage == crate::state::ResizeCaptureStage::Snapshot
        })
        .map(|capture| capture.edge);
    let copied = copy_shell_page(state, renderer, output);
    match copied {
        Ok(Some((buffer, pixels, size))) => {
            let scale = output.current_scale().fractional_scale();
            let samples = frame_samples(&pixels, size, frame_source, surface_source, scale);
            tracing::info!(?size, window = %window, "moldura copiada pelo compositor");
            state.grab_shell_snapshot = Some(crate::state::GrabShellSnapshot {
                window: window.clone(),
                buffer,
                frame_source,
                surface_source,
                samples,
            });
            if let Some(edge) = resize {
                // Resize com decoração do servidor: o SDK esconde a moldura e
                // confirma com `Command::GrabHidden`; só então o compositor
                // captura a página sem ela (fundo limpo das faixas expostas).
                if let Some(capture) = state.resize_capture.as_mut() {
                    capture.stage = crate::state::ResizeCaptureStage::WaitHidden;
                    let output_name = capture.output.clone();
                    capture.armed_commit =
                        state.shell_commits.get(&output_name).copied().unwrap_or(0);
                }
                state.send_event(Event::Grab {
                    window,
                    kind: GrabKind::Resize,
                    edge,
                    pointer: WirePoint { x: 0.0, y: 0.0 },
                    output_id: output.name(),
                    cancelled: false,
                    phase: GrabPhase::Snapshot,
                });
            } else if from_grab {
                state.send_event(Event::Grab {
                    window,
                    kind: GrabKind::Move,
                    edge: None,
                    pointer: WirePoint { x: 0.0, y: 0.0 },
                    output_id: output.name(),
                    cancelled: false,
                    phase: GrabPhase::Snapshot,
                });
            } else {
                state.minimize_pending = Some((window.clone(), std::time::Instant::now()));
                state.send_event(Event::FrameCaptured { window });
            }
        }
        Ok(None) => {
            tracing::warn!("página do shell sem textura para copiar no grab");
            if !resize_capture_failed(state, &window) && !from_grab {
                state.minimize_pending = Some((window.clone(), std::time::Instant::now()));
                state.send_event(Event::FrameCaptured { window });
            }
        }
        Err(error) => {
            tracing::warn!(%error, "falha ao copiar a moldura; minimize segue sem cache");
            if !resize_capture_failed(state, &window) && !from_grab {
                state.minimize_pending = Some((window.clone(), std::time::Instant::now()));
                state.send_event(Event::FrameCaptured { window });
            }
        }
    }
}

/// Sem a cópia da moldura não há como esconder o DOM sem sumir a decoração:
/// um resize cai no caminho ao vivo em vez de prender o handshake.
fn resize_capture_failed(state: &mut Compositor, window: &str) -> bool {
    if state
        .resize_capture
        .as_ref()
        .is_some_and(|capture| capture.window == window)
    {
        state.resize_capture = None;
        tracing::warn!(window, "resize sem cópia da moldura; seguindo ao vivo");
        true
    } else {
        false
    }
}

/// Copia de uma página do shell: buffer pronto para desenhar, bytes crus para
/// amostragem e tamanho físico da textura.
type ShellPageCopy = (MemoryRenderBuffer, Vec<u8>, Size<i32, Buffer>);

/// Copia a página do shell inteira (pixels físicos, `Abgr8888`). Devolve o
/// buffer, os bytes crus para amostragem e o tamanho da textura.
fn copy_shell_page(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
) -> Result<Option<ShellPageCopy>, Box<dyn Error>> {
    let Some(surface) = state.shell_surface_for(&output.name()) else {
        return Ok(None);
    };
    let base = with_states(&surface, |states| {
        WaylandSurfaceRenderElement::from_surface(
            renderer,
            &surface,
            states,
            Point::<f64, Physical>::from((0.0, 0.0)),
            1.0,
            Kind::Unspecified,
        )
    })?;
    let Some(base) = base else {
        return Ok(None);
    };
    let WaylandSurfaceTexture::Texture(texture) = base.texture() else {
        return Ok(None);
    };
    let size = texture.size();
    let copied = renderer.copy_texture(texture, Rectangle::from_size(size), Fourcc::Abgr8888)?;
    let pixels = renderer.map_texture(&copied)?.to_vec();
    let buffer =
        MemoryRenderBuffer::from_slice(&pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None);
    Ok(Some((buffer, pixels, size)))
}

/// Amostras dentro da moldura pintada (fora do buraco da superfície). Elas
/// reconhecem o commit em que o DOM escondeu a janela: nesse commit todos os
/// pontos da moldura passam a mostrar o papel de parede.
fn frame_samples(
    pixels: &[u8],
    size: Size<i32, Buffer>,
    frame: Rect,
    surface: Rect,
    scale: f64,
) -> Vec<crate::state::FrameSample> {
    let frame_px: Rectangle<i32, Physical> = logical_rect(frame).to_physical_precise_round(scale);
    let surface_px: Rectangle<i32, Physical> =
        logical_rect(surface).to_physical_precise_round(scale);
    let mut samples = Vec::new();
    if frame_px.size.w <= 4 || frame_px.size.h <= 4 || size.w <= 0 || size.h <= 0 {
        return samples;
    }
    let mut push = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= size.w || y >= size.h {
            return;
        }
        if x >= surface_px.loc.x
            && x < surface_px.loc.x + surface_px.size.w
            && y >= surface_px.loc.y
            && y < surface_px.loc.y + surface_px.size.h
        {
            return;
        }
        let offset = ((y as usize) * (size.w as usize) + x as usize) * 4;
        if offset + 4 <= pixels.len() {
            samples.push((
                offset,
                [
                    pixels[offset],
                    pixels[offset + 1],
                    pixels[offset + 2],
                    pixels[offset + 3],
                ],
            ));
        }
    };
    let inset = 2;
    let left = frame_px.loc.x + inset;
    let right = frame_px.loc.x + frame_px.size.w - inset;
    let top = frame_px.loc.y + inset;
    let bottom = frame_px.loc.y + frame_px.size.h - inset;
    // Faixa superior (titlebar na decoração padrão).
    if surface_px.loc.y - top > 4 {
        let y = (top + surface_px.loc.y) / 2;
        for step in 1..=8 {
            push(left + (right - left) * step / 9, y);
        }
    }
    // Faixa inferior.
    let hole_bottom = surface_px.loc.y + surface_px.size.h;
    if bottom - hole_bottom > 4 {
        let y = (hole_bottom + bottom) / 2;
        for step in 1..=8 {
            push(left + (right - left) * step / 9, y);
        }
    }
    // Faixas laterais.
    if surface_px.loc.x - left > 4 {
        let x = (left + surface_px.loc.x) / 2;
        for step in 1..=4 {
            push(x, top + (bottom - top) * step / 5);
        }
    }
    let hole_right = surface_px.loc.x + surface_px.size.w;
    if right - hole_right > 4 {
        let x = (hole_right + right) / 2;
        for step in 1..=4 {
            push(x, top + (bottom - top) * step / 5);
        }
    }
    samples
}

fn samples_match(pixels: &[u8], samples: &[crate::state::FrameSample]) -> bool {
    !samples.is_empty()
        && samples
            .iter()
            .all(|(offset, pixel)| pixels.get(*offset..*offset + 4) == Some(pixel.as_slice()))
}

/// Handshake do resize SSD. Depois que o shell confirma a moldura escondida,
/// copia a página sem ela e passa a usá-la como plano de fundo: as faixas que
/// o encolhimento expõe mostram o papel de parede real, nunca os pixels da
/// moldura/sombra do commit anterior. Com o fundo guardado, pede ao SDK para
/// mostrar a moldura de novo; no commit seguinte o desenho volta ao vivo.
pub fn capture_resize_background(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
) {
    let output_name = output.name();
    let Some(capture) = state.resize_capture.as_ref() else {
        return;
    };
    if capture.output != output_name {
        return;
    }
    let window = capture.window.clone();
    let edge = capture.edge;
    let stage = capture.stage;
    let armed_commit = capture.armed_commit;
    let started_at = capture.started_at;
    let seq = state.shell_commits.get(&output_name).copied().unwrap_or(0);
    match stage {
        crate::state::ResizeCaptureStage::Snapshot
        | crate::state::ResizeCaptureStage::WaitHidden => {}
        crate::state::ResizeCaptureStage::WaitCommit => {
            if seq <= armed_commit {
                return;
            }
            // O commit posterior ao ack pode ainda ser um buffer já em
            // trânsito com a moldura. As amostras distinguem: enquanto a
            // moldura estiver nos pixels, espera o próximo commit. O limite de
            // tempo evita deixar a janela escondida para sempre se a página
            // nunca mudar (nesse caso o resize segue ao vivo).
            let timed_out = started_at.elapsed() >= std::time::Duration::from_millis(250);
            let mut captured = None;
            let mut abort = false;
            match copy_shell_page(state, renderer, output) {
                Ok(Some((buffer, pixels, _size))) => {
                    let still_framed = state
                        .grab_shell_snapshot
                        .as_ref()
                        .is_some_and(|snapshot| samples_match(&pixels, &snapshot.samples));
                    if still_framed && !timed_out {
                        tracing::debug!(
                            window = %window,
                            "commit do resize ainda com a moldura; aguardando o próximo"
                        );
                    } else if still_framed {
                        abort = true;
                        tracing::warn!(
                            window = %window,
                            "fundo limpo do resize não apareceu; seguindo ao vivo"
                        );
                    } else {
                        captured = Some(buffer);
                    }
                }
                Ok(None) => {
                    abort = timed_out;
                    tracing::warn!("resize sem textura do shell para o fundo limpo");
                }
                Err(error) => {
                    abort = timed_out;
                    tracing::warn!(%error, "falha ao copiar o fundo limpo do resize");
                }
            }
            if let Some(buffer) = captured {
                state.resize_background = Some(crate::state::ResizeBackground {
                    output: output_name.clone(),
                    buffer,
                });
                if let Some(capture) = state.resize_capture.as_mut() {
                    capture.stage = crate::state::ResizeCaptureStage::WaitResumeCommit;
                    capture.armed_commit = seq;
                }
                state.send_event(Event::Grab {
                    window,
                    kind: GrabKind::Resize,
                    edge,
                    pointer: WirePoint { x: 0.0, y: 0.0 },
                    output_id: output_name,
                    cancelled: false,
                    phase: GrabPhase::Resume,
                });
                tracing::info!("fundo limpo do resize capturado");
            } else if abort {
                if let Some(capture) = state.resize_capture.as_mut() {
                    capture.stage = crate::state::ResizeCaptureStage::WaitResumeCommit;
                    capture.armed_commit = seq;
                }
                state.send_event(Event::Grab {
                    window,
                    kind: GrabKind::Resize,
                    edge,
                    pointer: WirePoint { x: 0.0, y: 0.0 },
                    output_id: output_name,
                    cancelled: false,
                    phase: GrabPhase::Resume,
                });
            } else if let Some(capture) = state.resize_capture.as_mut() {
                capture.armed_commit = seq;
            }
        }
        crate::state::ResizeCaptureStage::WaitResumeCommit => {
            if seq <= armed_commit {
                return;
            }
            if state
                .grab_shell_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.window == window)
            {
                state.grab_shell_snapshot = None;
            }
            state.resize_capture = None;
            tracing::info!("moldura do resize visível de novo; desenho ao vivo");
        }
    }
}

/// Elemento da moldura durante o grab: origem é a cópia feita no início e o
/// destino acompanha o cliente no Space, sem depender da pintura do WebKit.
fn grab_shell_region_element(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
    key: &str,
    source: Rect,
    destination: Rect,
    shell_round: Option<(f64, CornerMask)>,
) -> Result<Option<GrabShellElement>, Box<dyn Error>> {
    let Some(buffer) = state
        .grab_shell_snapshot
        .as_ref()
        .map(|snapshot| snapshot.buffer.clone())
    else {
        return Ok(None);
    };
    shell_memory_region_element(
        state,
        renderer,
        output,
        key,
        &buffer,
        source,
        destination,
        shell_round,
    )
}

/// Região de memória cujo id vive no mapa das regiões do shell.
#[allow(clippy::too_many_arguments)]
fn shell_memory_region_element(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
    key: &str,
    buffer: &MemoryRenderBuffer,
    source: Rect,
    destination: Rect,
    shell_round: Option<(f64, CornerMask)>,
) -> Result<Option<GrabShellElement>, Box<dyn Error>> {
    let id = state
        .shell_region_ids
        .entry(key.to_string())
        .or_insert_with(Id::new)
        .clone();
    memory_region_element(
        renderer,
        output,
        id,
        buffer,
        source,
        destination,
        shell_round,
    )
}

/// Recorta um buffer de memória (cópia congelada) para um retângulo lógico do
/// output. Usado pela moldura do grab, pelo fundo limpo do resize e pelo
/// cursor do ponteiro. O id vem de fora: cada uso precisa de uma identidade
/// estável no damage tracker, e só as regiões do shell vivem no mapa que é
/// podado a cada quadro.
#[allow(clippy::too_many_arguments)]
fn memory_region_element(
    renderer: &mut GlesRenderer,
    output: &Output,
    id: Id,
    buffer: &MemoryRenderBuffer,
    source: Rect,
    destination: Rect,
    shell_round: Option<(f64, CornerMask)>,
) -> Result<Option<GrabShellElement>, Box<dyn Error>> {
    let scale = Scale::from(output.current_scale().fractional_scale());
    let base = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        Point::<f64, Physical>::from((0.0, 0.0)),
        buffer,
        None,
        None,
        None,
        Kind::Unspecified,
    )?;
    let source_physical = logical_rect(source).to_physical_precise_round(scale);
    let Some(cropped) = CropRenderElement::from_element(base, scale, source_physical) else {
        return Ok(None);
    };
    let destination_physical = logical_rect(destination).to_physical_precise_round(scale);
    // Reescala o recorte para o destino. No move os tamanhos são iguais (fator
    // 1, sem distorção); no resize só a fatia central do fundo estica — as
    // fatias de texto/botões têm origem e destino do mesmo tamanho (fator 1).
    let fit = if source_physical.size.w > 0 && source_physical.size.h > 0 {
        Scale::from((
            f64::from(destination_physical.size.w) / f64::from(source_physical.size.w),
            f64::from(destination_physical.size.h) / f64::from(source_physical.size.h),
        ))
    } else {
        Scale::from(1.0)
    };
    let rescaled = RescaleRenderElement::from_element(cropped, source_physical.loc, fit);
    let relocated =
        RelocateRenderElement::from_element(rescaled, destination_physical.loc, Relocate::Absolute);
    let bands = match shell_round {
        Some((radius, mask)) if radius > 0.0 => rounded_bands(
            destination_physical,
            (radius * scale.x).round() as i32,
            mask,
            true,
        ),
        _ => vec![destination_physical],
    };
    Ok(Some(RegionRenderElement {
        id,
        inner: BandedElement {
            inner: relocated,
            scale,
            bands,
        },
    }))
}

/// Recorta a área visível de um cliente e a apresenta em escala `contain` no
/// retângulo publicado por Window.Preview. O destino é calculado diretamente:
/// reescala em torno da origem real da janela e reloca o conteúdo para o centro
/// do retângulo do preview. Os ids são próprios do mirror: o damage do preview
/// não se confunde com o da janela original.
#[allow(clippy::too_many_arguments)]
fn mirror_region_elements(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
    output_geo: Rectangle<i32, Logical>,
    key: &str,
    window_id: &str,
    destination: Rect,
    radius: f64,
    used_keys: &mut HashSet<String>,
) -> Vec<MirrorElement> {
    let Some(window) = state
        .space
        .elements()
        .find(|window| {
            window.toplevel().is_some_and(|toplevel| {
                let surface = toplevel.wl_surface();
                surface.id().to_string() == window_id
                    && !state.is_shell_surface(surface)
                    && !state.is_privileged_surface(surface)
            })
        })
        .cloned()
    else {
        return Vec::new();
    };
    let Some(location) = state.space.element_location(&window) else {
        return Vec::new();
    };
    let scale = Scale::from(output.current_scale().fractional_scale());
    let render_location =
        (location - output_geo.loc - window.geometry().loc).to_physical_precise_round(scale);
    let dest = logical_rect(destination).to_physical_precise_round(scale);
    let reference: Size<i32, Physical> = window.geometry().size.to_physical_precise_round(scale);
    if dest.size.w <= 0 || dest.size.h <= 0 || reference.w <= 0 || reference.h <= 0 {
        return Vec::new();
    }
    let fit = f64::min(
        f64::from(dest.size.w) / f64::from(reference.w),
        f64::from(dest.size.h) / f64::from(reference.h),
    );
    let fit = Scale::from(fit);
    let content_size: Size<i32, Physical> = reference.to_f64().upscale(fit).to_i32_round();
    let align = Point::from((
        (dest.size.w - content_size.w) / 2,
        (dest.size.h - content_size.h) / 2,
    ));
    let offset = dest.loc + align - render_location;
    let all_corners = CornerMask {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
    };
    // Mirror é conteúdo de cliente: usa o piso do círculo (fora do arco), ao
    // contrário do recorte do próprio shell, que fica estritamente dentro.
    let bands = rounded_bands(dest, (radius * scale.x).round() as i32, all_corners, false);
    window
        .render_elements::<ClientElement>(renderer, render_location, scale, 1.0)
        .into_iter()
        .enumerate()
        .map(|(index, element)| {
            let rescaled = RescaleRenderElement::from_element(element, render_location, fit);
            let inner = RelocateRenderElement::from_element(rescaled, offset, Relocate::Relative);
            let element_key = format!("{key}:{index}");
            used_keys.insert(element_key.clone());
            let id = state
                .shell_region_ids
                .entry(element_key)
                .or_insert_with(Id::new)
                .clone();
            RegionRenderElement {
                id,
                inner: BandedElement {
                    inner,
                    scale,
                    bands: bands.clone(),
                },
            }
        })
        .collect()
}

/// Aplica um minimize pendente no próximo quadro, sem esperar o commit do
/// WebKit: a janela já foi escondida no DOM pelo evento `frameCaptured`.
fn apply_pending_minimize(state: &mut Compositor) {
    let Some((window, requested_at)) = state.minimize_pending.clone() else {
        return;
    };
    if requested_at.elapsed() < std::time::Duration::from_millis(32) {
        return;
    }
    state.minimize_pending = None;
    state
        .window_flags
        .entry(window.clone())
        .or_default()
        .minimized = true;
    tracing::info!(window, "janela minimizada pelo shell");
    state.send_snapshot();
}

/// Monta a cena na ordem em que os backends esperam: front-to-back.
///
/// `include_cursor` coloca o ponteiro no topo da lista. Só o DRM o quer: lá não
/// existe cursor do sistema. No winit o host já desenha o seu, e desenhar o
/// nosso daria dois cursores sobrepostos.
pub fn build_elements_for_output(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
    include_cursor: bool,
) -> Result<Vec<FwRenderElement>, Box<dyn Error>> {
    let mut elements = scene_elements_for_output(state, renderer, output)?;
    if include_cursor {
        if let Some(cursor) = pointer_cursor_element(state, renderer, output)? {
            // Índice 0 numa lista front-to-back: é o último a ser pintado.
            elements.insert(0, cursor);
        }
    }
    Ok(elements)
}

fn scene_elements_for_output(
    state: &mut Compositor,
    renderer: &mut GlesRenderer,
    output: &Output,
) -> Result<Vec<FwRenderElement>, Box<dyn Error>> {
    let output_geo = state
        .space
        .output_geometry(output)
        .ok_or("output não mapeado no Space")?;
    let scale = Scale::from(output.current_scale().fractional_scale());
    let output_name = output.name();
    capture_grab_shell(state, renderer, output);
    capture_resize_background(state, renderer, output);
    apply_pending_minimize(state);
    let regions = state.shell_regions.get(&output_name).cloned();
    let committed_regions = state
        .shell_committed_regions
        .get(&output_name)
        .cloned()
        .unwrap_or_default();

    let Some(regions) = regions else {
        // Antes da primeira publicação do SDK, preserva o comportamento dos
        // spikes e do período de inicialização: a página WebKit é uma janela.
        return Ok(state
            .space
            .elements()
            .rev()
            .filter_map(|window| {
                let location = state.space.element_location(window)? - output_geo.loc;
                let render_location =
                    (location - window.geometry().loc).to_physical_precise_round(scale);
                Some(
                    window
                        .render_elements::<FwRenderElement>(renderer, render_location, scale, 1.0)
                        .into_iter(),
                )
            })
            .flatten()
            .collect());
    };

    let mut elements = Vec::new();
    // Área realmente pintada pelas peças do shell (faixas arredondadas
    // inclusas). O fundo só é recortado onde há pintura: nos vazados dos
    // cantos o fundo continua visível, como manda a ADR-007.
    let mut coverage = Vec::new();
    let mut used_keys = HashSet::new();

    // Mirrors ficam acima do cartão que os contém. Se fossem intercalados na
    // ordem DOM, o fundo opaco de .task-peek pintaria por cima do preview.
    for region in regions.iter().rev().filter(|region| {
        region.kind == ShellRegionKind::Overlay && region.window.is_some() && !region.hit_only
    }) {
        if !region.passthrough {
            push_coverage(&mut coverage, region.rect, region.radius, ALL_CORNERS);
        }
        let key = format!("{}:{}", output_name, region.id);
        let window_id = region.window.as_deref().unwrap_or_default();
        elements.extend(
            mirror_region_elements(
                state,
                renderer,
                output,
                output_geo,
                &key,
                window_id,
                region.rect,
                region.radius,
                &mut used_keys,
            )
            .into_iter()
            .map(FwRenderElement::Mirror),
        );
        // O cartão do preview é uma região do shell: sua cor/opacidade vem do
        // DOM (por exemplo `style={{ background: "orange" }}`). Vem DEPOIS do
        // espelho na lista front-to-back: o mirror cobre o miolo e o cartão
        // preenche só as sobras do `contain`.
        if !region.passthrough {
            if let Some(source) = committed_regions
                .iter()
                .find(|candidate| candidate.id == region.id)
            {
                let card_key = format!("{}:card", key);
                used_keys.insert(card_key.clone());
                let shell_round = (region.radius > 0.0).then_some((region.radius, ALL_CORNERS));
                if let Some(card) = shell_region_element(
                    state,
                    renderer,
                    output,
                    &card_key,
                    source.rect,
                    region.rect,
                    shell_round,
                )? {
                    elements.push(FwRenderElement::Shell(card));
                }
            }
        }
    }

    let preview_holes: Vec<Rect> = regions
        .iter()
        .filter(|region| {
            region.kind == ShellRegionKind::Overlay && region.window.is_some() && !region.hit_only
        })
        .map(|region| region.rect)
        .collect();
    for region in regions.iter().rev() {
        if region.kind != ShellRegionKind::Overlay || region.hit_only || region.window.is_some() {
            continue;
        }
        let Some(source) = committed_regions
            .iter()
            .find(|candidate| candidate.id == region.id)
        else {
            continue;
        };
        // Cartões de overlay não pintam por cima dos previews: cada buraco de
        // mirror vira uma subtração da região do cartão, e o mirror (desenhado
        // antes, portanto acima) preenche exatamente esse retângulo.
        let mut destination_pieces = vec![region.rect];
        let mut source_pieces = vec![source.rect];
        for hole in &preview_holes {
            destination_pieces = destination_pieces
                .into_iter()
                .flat_map(|piece| subtract(piece, *hole))
                .collect();
            source_pieces = source_pieces
                .into_iter()
                .flat_map(|piece| subtract(piece, *hole))
                .collect();
        }
        for (index, (source_piece, destination_piece)) in source_pieces
            .into_iter()
            .zip(destination_pieces)
            .enumerate()
        {
            let key = format!("{}:{}:{}", output_name, region.id, index);
            used_keys.insert(key.clone());
            let corners = outer_corners(destination_piece, region.rect);
            if !region.passthrough {
                push_coverage(&mut coverage, destination_piece, region.radius, corners);
            }
            let shell_round = (region.radius > 0.0).then_some((region.radius, corners));
            if let Some(element) = shell_region_element(
                state,
                renderer,
                output,
                &key,
                source_piece,
                destination_piece,
                shell_round,
            )? {
                elements.push(FwRenderElement::Shell(element));
            }
        }
    }

    let windows = state.space.elements().cloned().collect::<Vec<_>>();
    for window in windows.iter().rev() {
        let Some(toplevel) = window.toplevel() else {
            continue;
        };
        if state.is_shell_surface(toplevel.wl_surface()) {
            continue;
        }
        if state
            .window_flags
            .get(&toplevel.wl_surface().id().to_string())
            .is_some_and(|flags| flags.minimized)
        {
            continue;
        }
        let Some(location) = state.space.element_location(window) else {
            continue;
        };
        let render_location =
            (location - output_geo.loc - window.geometry().loc).to_physical_precise_round(scale);
        let id = toplevel.wl_surface().id().to_string();
        // A lista é front-to-back: a moldura vem antes do cliente para que o
        // renderizador (que percorre de trás para frente) pinte o cliente e
        // depois a moldura por cima dele.
        for region in regions.iter().rev().filter(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(id.as_str())
                && !region.passthrough
                && !region.hit_only
        }) {
            let from_grab = state
                .grab_shell_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.window == id);
            // Durante o grab a origem do crop é a cópia congelada: usa os
            // retângulos capturados no início, não o committed_regions (que
            // anda com a geometria alvo do resize e amostraria preto).
            let source_frame_rect;
            let source_holes;
            if from_grab {
                let snapshot = state.grab_shell_snapshot.as_ref().unwrap();
                source_frame_rect = snapshot.frame_source;
                source_holes = vec![snapshot.surface_source];
            } else {
                let Some(source_frame) = committed_regions
                    .iter()
                    .find(|candidate| candidate.id == region.id)
                else {
                    continue;
                };
                source_frame_rect = source_frame.rect;
                source_holes = committed_regions
                    .iter()
                    .filter(|hole| {
                        hole.kind == ShellRegionKind::Frame
                            && hole.window.as_deref() == Some(id.as_str())
                            && hole.passthrough
                    })
                    .map(|hole| hole.rect)
                    .collect::<Vec<_>>();
            }
            let frame_destination = state.region_rect(region, window);
            let destination_holes = regions
                .iter()
                .filter(|hole| {
                    hole.kind == ShellRegionKind::Frame
                        && hole.window.as_deref() == Some(id.as_str())
                        && hole.passthrough
                })
                .map(|hole| state.region_rect(hole, window))
                .collect::<Vec<_>>();
            // Nunca pintar o retângulo inteiro da moldura sobre o cliente:
            // o miolo é o Window.Surface. As faixas restantes (a superior é a
            // titlebar) usam o mesmo crop WebKit e acompanham o cliente.
            let source_pieces =
                source_holes
                    .iter()
                    .fold(vec![source_frame_rect], |pieces, hole| {
                        pieces
                            .into_iter()
                            .flat_map(|piece| subtract(piece, *hole))
                            .collect::<Vec<_>>()
                    });
            let destination_pieces =
                destination_holes
                    .iter()
                    .fold(vec![frame_destination], |pieces, hole| {
                        pieces
                            .into_iter()
                            .flat_map(|piece| subtract(piece, *hole))
                            .collect::<Vec<_>>()
                    });
            for (index, (source, destination)) in source_pieces
                .into_iter()
                .zip(destination_pieces)
                .enumerate()
            {
                let key = format!("{}:{}:{}", output_name, region.id, index);
                used_keys.insert(key.clone());
                let corners = outer_corners(destination, frame_destination);
                push_coverage(&mut coverage, destination, region.radius, corners);
                tracing::trace!(
                    region = %region.id,
                    ?destination,
                    ?frame_destination,
                    ?corners,
                    radius = region.radius,
                    "peça de moldura montada"
                );
                let shell_round = (region.radius > 0.0).then_some((region.radius, corners));
                if from_grab {
                    // Move: cópia congelada realocada para o alvo (ghost-free).
                    // O resize não chega aqui (sem cópia): usa o caminho ao vivo
                    // abaixo, com o buffer WebKit reescalado para o alvo.
                    if let Some(element) = grab_shell_region_element(
                        state,
                        renderer,
                        output,
                        &key,
                        source,
                        destination,
                        shell_round,
                    )? {
                        elements.push(FwRenderElement::GrabShell(element));
                    }
                } else if let Some(element) = shell_region_element(
                    state,
                    renderer,
                    output,
                    &key,
                    source,
                    destination,
                    shell_round,
                )? {
                    elements.push(FwRenderElement::Shell(element));
                }
            }
        }
        let frame = regions.iter().find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(id.as_str())
                && !region.passthrough
                && region.radius > 0.0
        });
        let surface = regions.iter().find(|region| {
            region.kind == ShellRegionKind::Frame
                && region.window.as_deref() == Some(id.as_str())
                && region.passthrough
        });
        if let (Some(frame), Some(surface)) = (frame, surface) {
            let corner_mask = client_corner_mask(frame.rect, surface.rect);
            let radius_px = (frame.radius * scale.x).round() as i32;
            if let Some(target) = state.resize_targets.get(&id).copied() {
                // Durante o resize o cliente é reescalado para a geometria alvo
                // (a mesma da moldura), alinhando os dois sem overshoot: a
                // moldura segue o ponteiro e o cliente commitado atrasaria uns
                // pixels. O conteúdo estica só durante o arrasto; no release o
                // alvo some e o cliente volta ao tamanho commitado, nítido.
                let committed = window.geometry().size;
                let fit = Scale::from((
                    f64::from(target.width) / f64::from(committed.w.max(1)),
                    f64::from(target.height) / f64::from(committed.h.max(1)),
                ));
                let target_loc: Point<i32, Physical> = (
                    (f64::from(target.x) * scale.x).round() as i32,
                    (f64::from(target.y) * scale.y).round() as i32,
                )
                    .into();
                let target_size: Size<i32, Physical> = (
                    (f64::from(target.width) * scale.x).round() as i32,
                    (f64::from(target.height) * scale.y).round() as i32,
                )
                    .into();
                let offset = target_loc - render_location;
                let bands = rounded_bands(
                    Rectangle::new(target_loc, target_size),
                    radius_px,
                    corner_mask,
                    false,
                );
                elements.extend(
                    window
                        .render_elements::<ClientElement>(renderer, render_location, scale, 1.0)
                        .into_iter()
                        .enumerate()
                        .map(|(index, element)| {
                            let rescaled =
                                RescaleRenderElement::from_element(element, render_location, fit);
                            let inner = RelocateRenderElement::from_element(
                                rescaled,
                                offset,
                                Relocate::Relative,
                            );
                            let element_key = format!("{output_name}:{id}:resize-client:{index}");
                            used_keys.insert(element_key.clone());
                            let element_id = state
                                .shell_region_ids
                                .entry(element_key)
                                .or_insert_with(Id::new)
                                .clone();
                            FwRenderElement::Mirror(RegionRenderElement {
                                id: element_id,
                                inner: BandedElement {
                                    inner,
                                    scale,
                                    bands: bands.clone(),
                                },
                            })
                        }),
                );
            } else {
                let client_rect = Rectangle::new(
                    render_location,
                    window.geometry().size.to_physical_precise_round(scale),
                );
                let bands = rounded_bands(client_rect, radius_px, corner_mask, false);
                elements.extend(
                    window
                        .render_elements::<ClientElement>(renderer, render_location, scale, 1.0)
                        .into_iter()
                        .map(|inner| BandedElement {
                            inner,
                            scale,
                            bands: bands.clone(),
                        })
                        .map(FwRenderElement::RoundedClient),
                );
            }
        } else {
            elements.extend(window.render_elements::<FwRenderElement>(
                renderer,
                render_location,
                scale,
                1.0,
            ));
        }
    }

    let frozen_background = state
        .resize_background
        .as_ref()
        .filter(|background| background.output == output_name)
        .map(|background| background.buffer.clone());
    for region in regions.iter().rev() {
        if region.kind != ShellRegionKind::Background {
            continue;
        }
        let pieces = coverage.iter().fold(vec![region.rect], |pieces, cutter| {
            pieces
                .into_iter()
                .flat_map(|piece| subtract(piece, *cutter))
                .collect()
        });
        for (index, piece) in pieces.into_iter().enumerate() {
            let key = format!("{}:{}:{}", output_name, region.id, index);
            used_keys.insert(key.clone());
            if let Some(buffer) = frozen_background.as_ref() {
                // Resize SSD: o commit do WebKit ainda pode conter a moldura e
                // a sombra antigas. O fundo limpo (página sem a janela) mostra
                // o papel de parede real nas faixas expostas pelo encolhimento.
                if let Some(element) = shell_memory_region_element(
                    state, renderer, output, &key, buffer, piece, piece, None,
                )? {
                    elements.push(FwRenderElement::GrabShell(element));
                }
            } else if let Some(element) =
                shell_region_element(state, renderer, output, &key, piece, piece, None)?
            {
                elements.push(FwRenderElement::Shell(element));
            }
        }
    }

    state
        .shell_region_ids
        .retain(|key, _| used_keys.contains(key));
    Ok(elements)
}

#[cfg(test)]
mod tests {
    use super::{
        client_corner_mask, damage_for_dst, frame_samples, grab_pending_for, outer_corners,
        push_coverage, rounded_bands, samples_match, subtract, BandedElement, CornerMask,
        ALL_CORNERS,
    };
    use fw_ipc::messages::Rect;
    use smithay::{
        backend::renderer::{
            element::{solid::SolidColorRenderElement, Element, Id, Kind},
            utils::CommitCounter,
            Color32F,
        },
        utils::{Point, Rectangle, Scale},
    };

    #[test]
    fn pendencia_de_copia_serve_o_output_da_janela() {
        let pending = Some(("wl_surface@22".to_string(), true, "DP-3".to_string()));
        assert_eq!(
            grab_pending_for(&pending, "DP-3"),
            Some(("wl_surface@22".to_string(), true))
        );
        // O outro output composto primeiro não pode consumir a pendência: a
        // página dele não tem a região da janela e a origem sairia 0×0.
        assert_eq!(grab_pending_for(&pending, "HDMI-A-1"), None);
        assert_eq!(grab_pending_for(&None, "DP-3"), None);
    }

    #[test]
    fn coverage_of_a_rounded_piece_leaves_the_corner_wedges_to_the_background() {
        let rect = Rect {
            x: 100.0,
            y: 100.0,
            width: 40.0,
            height: 30.0,
        };
        let mut coverage = Vec::new();
        push_coverage(&mut coverage, rect, 8.0, ALL_CORNERS);
        let contains = |x: f64, y: f64| {
            coverage.iter().any(|piece| {
                piece.x <= x
                    && x < piece.x + piece.width
                    && piece.y <= y
                    && y < piece.y + piece.height
            })
        };
        // O pixel do canto, fora do arco, fica para o fundo (papel de parede):
        assert!(!contains(100.0, 100.0), "canto superior esquerdo vazado");
        assert!(!contains(139.5, 129.5), "canto inferior direito vazado");
        // O miolo é coberto pela peça:
        assert!(contains(120.0, 115.0), "miolo coberto");
    }

    #[test]
    fn coverage_of_a_square_piece_is_the_whole_rect() {
        let rect = Rect {
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
        };
        let mut coverage = Vec::new();
        push_coverage(&mut coverage, rect, 0.0, ALL_CORNERS);
        assert_eq!(coverage, vec![rect]);
    }

    #[test]
    fn banded_element_claims_opaque_only_inside_the_painted_bands() {
        let geometry = Rectangle::new((100, 100).into(), (40, 30).into());
        let bands = rounded_bands(geometry, 8, ALL_CORNERS, true);
        let element = BandedElement {
            inner: SolidColorRenderElement::new(
                Id::new(),
                geometry,
                CommitCounter::default(),
                Color32F::from([1.0, 1.0, 1.0, 1.0]),
                Kind::Unspecified,
            ),
            scale: Scale::from(1.0),
            bands,
        };
        let opaque = element.opaque_regions(Scale::from(1.0));
        // O canto (fora do arco, nunca pintado) não pode ser declarado opaco:
        // senão o tracker poda o que está atrás e o canto fica escuro.
        assert!(!opaque.iter().any(|rect| {
            rect.loc.x <= 0 && rect.loc.y <= 0 && rect.size.w > 0 && rect.size.h > 0
        }));
        // O miolo continua opaco:
        assert!(opaque
            .iter()
            .any(|rect| rect.contains_rect(Rectangle::new((10, 10).into(), (20, 10).into()))));
    }

    #[test]
    fn damage_is_converted_from_element_space_into_each_band_dst() {
        let damage = vec![Rectangle::new((10, 20).into(), (30, 40).into())];
        let bands = damage_for_dst(
            &damage,
            Point::from((100, 200)),
            Rectangle::new((105, 215).into(), (50, 50).into()),
        );
        assert_eq!(bands, vec![Rectangle::new((5, 5).into(), (30, 40).into())]);
    }

    #[test]
    fn shell_bands_stay_inside_the_corner_curve() {
        let rect = Rectangle::new((0, 0).into(), (40, 30).into());
        let all = CornerMask {
            top_left: true,
            top_right: true,
            bottom_left: true,
            bottom_right: true,
        };
        let outer = rounded_bands(rect, 8, all, false);
        let within = rounded_bands(rect, 8, all, true);
        assert!(within.len() >= outer.len());
        for band in &within {
            assert!(outer.iter().any(|piece| piece.contains_rect(*band)));
        }
    }

    #[test]
    fn bottom_corner_curve_is_the_mirror_of_the_top_one() {
        let rect = Rectangle::new((0, 0).into(), (40, 30).into());
        let all = CornerMask {
            top_left: true,
            top_right: true,
            bottom_left: true,
            bottom_right: true,
        };
        for within in [false, true] {
            let bands = rounded_bands(rect, 8, all, within);
            // A última linha do retângulo precisa do mesmo inset da primeira:
            // canto de baixo arredondado para fora, não reto nem invertido.
            let first = bands
                .iter()
                .find(|band| band.loc.y == rect.loc.y)
                .copied()
                .expect("faixa do topo");
            let last = bands
                .iter()
                .find(|band| band.loc.y + band.size.h == rect.loc.y + rect.size.h)
                .copied()
                .expect("faixa da base");
            assert_eq!(
                (first.loc.x, first.size.w),
                (last.loc.x, last.size.w),
                "within={within}: base deve espelhar o topo"
            );
            assert!(last.loc.x > rect.loc.x, "within={within}: base arredondada");
            // Simetria linha a linha: a faixa que contém a i-ésima linha de
            // baixo espelha a que contém a i-ésima linha de cima (faixas
            // contíguas de mesmo inset são mescladas, então procuramos por
            // contenção, não por início exato).
            let band_at = |y: i32| {
                bands
                    .iter()
                    .find(|band| band.loc.y <= y && y < band.loc.y + band.size.h)
                    .map(|band| (band.loc.x, band.size.w))
            };
            let top_row = |row: i32| band_at(row);
            let bottom_row = |row: i32| band_at(rect.size.h - 1 - row);
            for row in 0..8 {
                assert_eq!(top_row(row), bottom_row(row), "within={within} row={row}");
            }
        }
    }

    #[test]
    fn overlay_piece_keeps_only_the_outer_corners_rounded() {
        let card = Rect {
            x: 600.0,
            y: 600.0,
            width: 260.0,
            height: 160.0,
        };
        let hole = Rect {
            x: 625.0,
            y: 640.0,
            width: 220.0,
            height: 130.0,
        };
        let pieces = subtract(card, hole);
        let top = pieces
            .iter()
            .find(|piece| piece.y == card.y)
            .copied()
            .expect("faixa superior do cartão");
        assert_eq!(
            outer_corners(top, card),
            CornerMask {
                top_left: true,
                top_right: true,
                bottom_left: false,
                bottom_right: false,
            }
        );
    }

    #[test]
    fn titlebar_keeps_client_top_square_and_rounds_the_outer_bottom() {
        let frame = Rect {
            x: 100.0,
            y: 68.0,
            width: 696.0,
            height: 526.0,
        };
        let surface = Rect {
            x: 100.0,
            y: 100.0,
            width: 696.0,
            height: 494.0,
        };
        let corners = client_corner_mask(frame, surface);
        assert_eq!(
            corners,
            CornerMask {
                top_left: false,
                top_right: false,
                bottom_left: true,
                bottom_right: true,
            }
        );
        let bands = rounded_bands(
            Rectangle::new((100, 100).into(), (40, 30).into()),
            8,
            corners,
            false,
        );
        assert_eq!(
            bands.first().map(|band| (band.loc.x, band.size.w)),
            Some((100, 40))
        );
        assert!(bands
            .iter()
            .any(|band| band.loc.y >= 122 && band.loc.x > 100 && band.size.w < 40));
    }

    #[test]
    fn subtract_returns_the_whole_rect_without_intersection() {
        let rect = Rect {
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
        };
        let cutter = Rect {
            x: 100.0,
            y: 100.0,
            width: 5.0,
            height: 5.0,
        };
        assert_eq!(subtract(rect, cutter), vec![rect]);
    }

    #[test]
    fn frame_minus_surface_keeps_only_the_titlebar_above_the_client() {
        let frame = Rect {
            x: 100.0,
            y: 68.0,
            width: 696.0,
            height: 526.0,
        };
        let surface = Rect {
            x: 100.0,
            y: 100.0,
            width: 696.0,
            height: 494.0,
        };
        assert_eq!(
            subtract(frame, surface),
            vec![Rect {
                x: 100.0,
                y: 68.0,
                width: 696.0,
                height: 32.0,
            }]
        );
    }

    #[test]
    fn subtract_removes_an_inner_rect_without_duplicate_pixels() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let cutter = Rect {
            x: 20.0,
            y: 30.0,
            width: 40.0,
            height: 50.0,
        };
        let pieces = subtract(rect, cutter);
        assert_eq!(pieces.len(), 4);
        let area: f64 = pieces.iter().map(|piece| piece.width * piece.height).sum();
        assert_eq!(area, 100.0 * 100.0 - 40.0 * 50.0);
    }

    #[test]
    fn resize_samples_live_in_the_titlebar_and_detect_the_clean_commit() {
        // 200x100, moldura inteira e buraco da superfície abaixo da titlebar.
        let size = smithay::utils::Size::<i32, smithay::utils::Buffer>::from((200, 100));
        let pixels = vec![7u8; 200 * 100 * 4];
        let frame = Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        };
        let surface = Rect {
            x: 0.0,
            y: 40.0,
            width: 200.0,
            height: 60.0,
        };
        let samples = frame_samples(&pixels, size, frame, surface, 1.0);
        assert_eq!(samples.len(), 8, "uma amostra por coluna da titlebar");
        for (offset, _) in &samples {
            let y = (*offset / 4) / 200;
            assert!((2..38).contains(&y), "amostra fora da titlebar: y={y}");
        }
        assert!(samples_match(&pixels, &samples), "buffer idêntico à cópia");
        let mut hidden = pixels.clone();
        for (offset, _) in &samples {
            hidden[*offset..*offset + 4].copy_from_slice(&[200, 10, 30, 255]);
        }
        assert!(
            !samples_match(&hidden, &samples),
            "papel de parede no lugar da moldura"
        );
    }
}
