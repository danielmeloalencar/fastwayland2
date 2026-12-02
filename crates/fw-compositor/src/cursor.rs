//! Cursor do ponteiro desenhado pelo próprio compositor.
//!
//! No backend DRM não existe cursor do sistema: quem compõe o quadro é o
//! compositor, e o Smithay 0.7 entrega apenas o *estado* que o cliente pediu
//! ([`smithay::input::pointer::CursorImageStatus`]) — nenhum elemento de
//! cursor. O fast-wayland desenha portanto as duas fontes que existem em
//! Wayland:
//!
//! - `Surface`: a superfície definida por `wl_pointer.set_cursor`/`wp_cursor`,
//!   com o hotspot declarado pelo cliente;
//! - `Named`: o nome CSS pedido por `cursor-shape-v2`, resolvido no tema
//!   XCursor do sistema (`XCURSOR_THEME`, `XCURSOR_SIZE`).
//!
//! A página WebKit não pode desenhar o cursor: ele tem de continuar a mover-se
//! enquanto a página está ocupada, e um cursor em DOM atrasaria um quadro lento
//! (a mesma razão registrada no projeto de referência, que também resolve o
//! tema no compositor).

use std::collections::HashMap;
use std::time::Instant;

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    input::pointer::CursorIcon,
    utils::{Buffer, Point, Size, Transform},
};
use xcursor::parser::{parse_xcursor, Image as XcursorImage};

/// Um quadro de cursor do tema, pronto para desenhar.
#[derive(Clone)]
pub struct Image {
    pub buffer: MemoryRenderBuffer,
    pub size: Size<i32, Buffer>,
    /// O pixel da ponta do cursor dentro desta imagem, em pixels do buffer.
    pub hotspot: Point<i32, Buffer>,
}

struct Frame {
    image: Image,
    /// Quanto este quadro dura, em ms (0 = cursor parado).
    delay: u32,
}

/// Um cursor do tema, com os quadros da animação quando houver.
struct Loaded {
    frames: Vec<Frame>,
    /// Duração total da animação: o quadro de um instante é um módulo.
    duration: u32,
}

impl Loaded {
    /// Quadro a desenhar em `millis` desde que o compositor começou. Um cursor
    /// parado tem duração 0 e cai sempre no índice 0, sem caso especial.
    fn frame(&self, millis: u32) -> Option<&Frame> {
        let first = self.frames.first()?;
        if self.duration == 0 {
            return Some(first);
        }
        let mut remaining = millis % self.duration;
        for frame in &self.frames {
            if remaining < frame.delay {
                return Some(frame);
            }
            remaining -= frame.delay;
        }
        self.frames.last()
    }
}

/// Nome de arquivo XCursor para um ícone CSS, na ordem em que o tema é
/// consultado. Os temas modernos (Adwaita) já publicam os nomes CSS; os
/// apelidos históricos cobrem temas antigos, e `left_ptr` é o nome X original
/// da seta — a última coisa a tentar antes de desistir.
fn candidates(icon: CursorIcon) -> Vec<&'static str> {
    let css = icon.name();
    let mut names = vec![css];
    if let Some(legacy) = legacy_name(css) {
        names.push(legacy);
    }
    names.push("left_ptr");
    if css != "default" {
        names.push("default");
    }
    names
}

fn legacy_name(css: &str) -> Option<&'static str> {
    Some(match css {
        "e-resize" => "right_side",
        "w-resize" => "left_side",
        "n-resize" => "top_side",
        "s-resize" => "bottom_side",
        "ne-resize" => "top_right_corner",
        "nw-resize" => "top_left_corner",
        "se-resize" => "bottom_right_corner",
        "sw-resize" => "bottom_left_corner",
        "ew-resize" => "sb_h_double_arrow",
        "ns-resize" => "sb_v_double_arrow",
        "wait" => "watch",
        "grab" => "hand1",
        "move" => "fleur",
        _ => return None,
    })
}

/// Os temas consultados, na ordem: `$XCURSOR_THEME`, Adwaita, hicolor, default.
fn theme_names() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(from_env) = std::env::var("XCURSOR_THEME") {
        if !from_env.is_empty() {
            names.push(from_env);
        }
    }
    for fallback in ["Adwaita", "hicolor", "default"] {
        if !names.iter().any(|name| name == fallback) {
            names.push(fallback.to_string());
        }
    }
    names
}

fn base_size_from_env() -> u32 {
    std::env::var("XCURSOR_SIZE")
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| (12..=256).contains(value))
        .unwrap_or(24)
}

/// Tema XCursor do sistema, com um cursor carregado por ícone e escala.
///
/// O cache existe porque a busca é chamada uma vez por quadro: reler o disco
/// sessenta vezes por segundo por um cursor já carregado é desperdício. A
/// entrada `None` também fica guardada — um nome que nenhum tema tem não volta
/// a ser procurado a cada quadro.
pub struct Theme {
    names: Vec<String>,
    base_size: u32,
    loaded: HashMap<(CursorIcon, i32), Option<Loaded>>,
    started: Instant,
}

impl Default for Theme {
    fn default() -> Self {
        Self::from_env()
    }
}

impl Theme {
    pub fn from_env() -> Self {
        Self {
            names: theme_names(),
            base_size: base_size_from_env(),
            loaded: HashMap::new(),
            started: Instant::now(),
        }
    }

    /// Pixels físicos pedidos ao tema para uma escala fracionária: num output
    /// 2x o cursor tem de sair em 48 px, não no tamanho nominal de 24.
    fn requested_pixels(&self, scale: f64) -> i32 {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        ((self.base_size as f64) * scale).round().max(12.0) as i32
    }

    /// O quadro do ícone pedido, ou `None` se nenhum tema o tem.
    pub fn image_for(&mut self, icon: CursorIcon, scale: f64) -> Option<Image> {
        let requested = self.requested_pixels(scale);
        let millis = self.started.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let names = self.names.clone();
        let key = (icon, requested);
        let loaded = self
            .loaded
            .entry(key)
            .or_insert_with(|| load_cursor(&names, icon, requested));
        loaded
            .as_ref()?
            .frame(millis)
            .map(|frame| frame.image.clone())
    }
}

/// Percorre os temas na ordem e devolve o primeiro cursor que existe. A
/// entrada `None` do cache é o resultado honesto de um tema sem aquele ícone:
/// fica guardada para não procurar de novo a cada quadro.
fn load_cursor(names: &[String], icon: CursorIcon, requested: i32) -> Option<Loaded> {
    for name in names {
        let theme = xcursor::CursorTheme::load(name);
        for candidate in candidates(icon) {
            let Some((path, _)) = theme.load_icon_with_depth(candidate) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let Some(images) = parse_xcursor(&bytes) else {
                continue;
            };
            if let Some(loaded) = frames_from(images, requested) {
                tracing::info!(
                    theme = %name,
                    cursor = candidate,
                    frames = loaded.frames.len(),
                    "cursor do tema carregado"
                );
                return Some(loaded);
            }
        }
    }
    tracing::warn!(cursor = icon.name(), "tema XCursor sem este cursor");
    None
}

/// Os quadros do arquivo que melhor servem o tamanho pedido. Um arquivo
/// XCursor traz várias sizes (24/32/48) e, para cursores animados, várias
/// frames da mesma size — por isso se filtra pela size e mantêm as frames.
fn frames_from(images: Vec<XcursorImage>, requested: i32) -> Option<Loaded> {
    if images.is_empty() {
        return None;
    }
    let chosen = images
        .iter()
        .map(|image| image.size as i32)
        .min_by_key(|size| (size - requested).abs())?;
    let frames: Vec<Frame> = images
        .into_iter()
        .filter(|image| image.size as i32 == chosen)
        .filter_map(|image| {
            let width = i32::try_from(image.width).ok()?;
            let height = i32::try_from(image.height).ok()?;
            if width <= 0 || height <= 0 {
                return None;
            }
            let size = Size::from((width, height));
            if image.pixels_rgba.len() < (width * height * 4) as usize {
                return None;
            }
            // O arquivo XCursor já vem com alfa pré-multiplicado, e a ordem dos
            // bytes de `Fourcc::Abgr8888` no nosso pipeline é R,G,B,A — a mesma
            // de `pixels_rgba`, nada a converter (confirmado pelo readback dos
            // PPMs do Gate G1, onde o azul do papel de parede sai na ordem).
            let buffer = MemoryRenderBuffer::from_slice(
                &image.pixels_rgba,
                Fourcc::Abgr8888,
                size,
                1,
                Transform::Normal,
                None,
            );
            Some(Frame {
                image: Image {
                    buffer,
                    size,
                    hotspot: Point::from((
                        i32::try_from(image.xhot).unwrap_or(0),
                        i32::try_from(image.yhot).unwrap_or(0),
                    )),
                },
                delay: image.delay,
            })
        })
        .collect();
    if frames.is_empty() {
        return None;
    }
    let duration = frames.iter().map(|frame| frame.delay).sum();
    Some(Loaded { frames, duration })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidatos_comecam_no_nome_css_e_terminam_no_padrao() {
        let names = candidates(CursorIcon::EResize);
        assert_eq!(names.first(), Some(&"e-resize"));
        assert!(names.contains(&"right_side"));
        assert!(names.contains(&"left_ptr"));
        assert_eq!(names.last(), Some(&"default"));
    }

    #[test]
    fn nomes_sem_repeticao() {
        let names = candidates(CursorIcon::Default);
        let mut vistos = std::collections::HashSet::new();
        for name in &names {
            assert!(vistos.insert(*name), "nome repetido: {name}");
        }
    }

    #[test]
    fn fallbacks_incluem_adwaita_e_hicolor() {
        let names = theme_names();
        assert!(names.contains(&"Adwaita".to_string()));
        assert!(names.contains(&"hicolor".to_string()));
    }

    #[test]
    fn tamanho_pedido_escale_com_o_output() {
        let theme = Theme {
            names: Vec::new(),
            base_size: 24,
            loaded: HashMap::new(),
            started: Instant::now(),
        };
        assert_eq!(theme.requested_pixels(1.0), 24);
        assert_eq!(theme.requested_pixels(2.0), 48);
        assert_eq!(theme.requested_pixels(1.5), 36);
        // Escala inválida não deixa o cursor desaparecer.
        assert_eq!(theme.requested_pixels(0.0), 24);
    }

    #[test]
    fn cursor_parado_usa_sempre_o_primeiro_quadro() {
        let loaded = Loaded {
            frames: vec![frame_of(1, 0), frame_of(2, 0)],
            duration: 0,
        };
        assert_eq!(loaded.frame(0).unwrap().image.size.w, 1);
        assert_eq!(loaded.frame(9_999).unwrap().image.size.w, 1);
    }

    #[test]
    fn animacao_escolhe_quadro_por_modulo() {
        let loaded = Loaded {
            frames: vec![frame_of(1, 10), frame_of(2, 10), frame_of(3, 10)],
            duration: 30,
        };
        assert_eq!(loaded.frame(0).unwrap().image.size.w, 1);
        assert_eq!(loaded.frame(15).unwrap().image.size.w, 2);
        assert_eq!(loaded.frame(29).unwrap().image.size.w, 3);
        assert_eq!(loaded.frame(30).unwrap().image.size.w, 1);
        assert_eq!(loaded.frame(45).unwrap().image.size.w, 2);
    }

    #[test]
    fn frames_do_arquivo_seguem_a_size_mais_pertida_do_tamanho_pedido() {
        let loaded = frames_from(
            vec![
                sample_image(24, 24, 1),
                sample_image(32, 32, 2),
                sample_image(32, 32, 3),
                sample_image(48, 48, 4),
            ],
            32,
        )
        .expect("frames");
        assert_eq!(loaded.frames.len(), 2, "mantém as duas frames da size 32");
        assert_eq!(loaded.frames[0].image.size, Size::from((32, 32)));
        assert_eq!(loaded.duration, 10, "as durações somam para o módulo");

        // Sem a size pedida, a mais próxima vence.
        let loaded = frames_from(vec![sample_image(24, 24, 1), sample_image(48, 48, 2)], 30)
            .expect("frames");
        assert_eq!(loaded.frames.len(), 1);
        assert_eq!(loaded.frames[0].image.size, Size::from((24, 24)));
    }

    #[test]
    fn arquivo_sem_imagens_validas_devolve_nada() {
        assert!(frames_from(Vec::new(), 24).is_none());
        let broken = XcursorImage {
            pixels_rgba: vec![0u8; 4], // menor que width*height*4
            ..sample_image(8, 8, 1)
        };
        assert!(frames_from(vec![broken], 24).is_none());
    }

    #[test]
    fn hotspot_vem_do_arquivo() {
        let loaded = frames_from(vec![sample_image(24, 24, 1)], 24).expect("frames");
        assert_eq!(loaded.frames[0].image.hotspot, Point::from((3, 2)));
    }

    #[test]
    fn tema_adwaita_real_tem_a_seta_e_o_cache_responde() {
        // Debian trixie publica /usr/share/icons/Adwaita/cursors/left_ptr. Sem
        // esse arquivo o teste não afirma nada, por isso é condicional.
        if !std::path::Path::new("/usr/share/icons/Adwaita/cursors/left_ptr").is_file() {
            return;
        }
        let mut theme = Theme::from_env();
        let image = theme
            .image_for(CursorIcon::Default, 1.0)
            .expect("Adwaita tem a seta padrão");
        assert!(image.size.w > 0 && image.size.h > 0);
        assert!(image.hotspot.x >= 0 && image.hotspot.y >= 0);
        let again = theme
            .image_for(CursorIcon::Default, 1.0)
            .expect("cache do mesmo cursor");
        assert_eq!(again.size, image.size);
    }

    fn frame_of(width: i32, delay: u32) -> Frame {
        Frame {
            image: Image {
                buffer: MemoryRenderBuffer::from_slice(
                    vec![0u8; (width * width * 4) as usize].as_slice(),
                    Fourcc::Abgr8888,
                    Size::from((width, width)),
                    1,
                    Transform::Normal,
                    None,
                ),
                size: Size::from((width, width)),
                hotspot: Point::from((0, 0)),
            },
            delay,
        }
    }

    fn sample_image(nominal: u32, real: u32, marker: u8) -> XcursorImage {
        let pixels = vec![marker; (real * real * 4) as usize];
        XcursorImage {
            size: nominal,
            width: real,
            height: real,
            xhot: 3,
            yhot: 2,
            delay: if nominal == 32 { 5 } else { 0 },
            pixels_rgba: pixels.clone(),
            pixels_argb: pixels,
        }
    }
}
