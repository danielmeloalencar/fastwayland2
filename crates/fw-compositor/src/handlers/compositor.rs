use std::sync::OnceLock;

use fw_ipc::GeometryRect;
use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_compositor, delegate_shm,
    reexports::wayland_server::{
        protocol::{wl_buffer, wl_surface::WlSurface},
        Client, Resource,
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, CompositorClientState, CompositorHandler,
            CompositorState,
        },
        shm::{ShmHandler, ShmState},
    },
};

use super::xdg_shell;
use crate::{state::ClientState, Compositor};

impl CompositorHandler for Compositor {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        match client.get_data::<ClientState>() {
            Some(state) => &state.compositor_state,
            None => {
                tracing::error!("cliente sem ClientState; usando estado vazio");
                static FALLBACK: OnceLock<CompositorClientState> = OnceLock::new();
                FALLBACK.get_or_init(CompositorClientState::default)
            }
        }
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        self.apply_geometry_transactions(&root);
        if let Some(output_name) = self.shell_output_of(&root) {
            *self.shell_commits.entry(output_name.clone()).or_default() += 1;
            // O IPC de regiões chega antes do pixels do DOM. Só agora a origem
            // dos crops pode avançar; durante o intervalo o compositor continua
            // usando o buffer anterior e relocando somente o destino. Cada host
            // só avança as regiões do SEU output: o commit de um monitor não
            // pode congelar/descasar o recorte do outro.
            if let Some(regions) = self.shell_regions.get(&output_name).cloned() {
                self.shell_committed_regions.insert(output_name, regions);
            }
            // O DOM já recebeu o `end` e voltou a mostrar a moldura. Só agora
            // que o pixels correspondentes foram commitados é seguro soltar a
            // cópia usada durante o grab; fazer isso no `end` causa a piscada.
            if let Some((window_id, ended_at)) = self.grab_release_pending.clone() {
                // Só libera a cópia quando o DOM já publicou o tamanho final
                // (superfície commitada == geometria viva da janela). Soltar
                // antes faria a moldura piscar de volta ao tamanho congelado.
                let caught_up = self
                    .space
                    .elements()
                    .find(|window| {
                        window.toplevel().is_some_and(|toplevel| {
                            toplevel.wl_surface().id().to_string() == window_id
                        })
                    })
                    .and_then(|window| self.space.element_geometry(window))
                    .map(|geometry| {
                        self.shell_committed_regions
                            .values()
                            .flatten()
                            .find(|region| {
                                region.kind == fw_ipc::messages::ShellRegionKind::Frame
                                    && region.window.as_deref() == Some(window_id.as_str())
                                    && region.passthrough
                            })
                            .map(|region| {
                                (region.rect.width - f64::from(geometry.size.w)).abs() < 1.0
                            })
                            .unwrap_or(true)
                    })
                    .unwrap_or(true);
                if ended_at.elapsed() >= std::time::Duration::from_millis(16) && caught_up {
                    if self
                        .grab_shell_snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.window == window_id)
                    {
                        self.grab_shell_snapshot = None;
                    }
                    self.resize_targets.remove(&window_id);
                    self.grab_release_pending = None;
                    // O DOM já commitou o tamanho final: as faixas expostas
                    // agora vêm do buffer vivo, sem o fundo congelado.
                    self.resize_background = None;
                }
            }
        }
        if !is_sync_subsurface(surface) {
            if let Some(window) = self.space.elements().find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == &root)
            }) {
                let before = window.geometry();
                window.on_commit();
                // O tamanho real só aparece no commit (foot é o exemplo:
                // configura 0x0 e depois comita 696x494). Sem isso a janela
                // nunca entra na lista do shell.
                if window.geometry() != before {
                    // Quando o cliente alcança a geometria alvo de um
                    // maximize/restore, o override do snapshot é descartado.
                    let root_id = root.id().to_string();
                    if let Some(geo) = self.space.element_geometry(window) {
                        let actual = GeometryRect {
                            x: geo.loc.x,
                            y: geo.loc.y,
                            width: geo.size.w,
                            height: geo.size.h,
                        };
                        if self.window_geometry_targets.get(&root_id) == Some(&actual) {
                            self.window_geometry_targets.remove(&root_id);
                        }
                        // resize_targets persiste até o fim do grab: a moldura
                        // segue a geometria viva durante TODO o resize, não só
                        // até o primeiro commit do cliente.
                    }
                    self.send_snapshot();
                }
            }
        }
        xdg_shell::handle_commit(&mut self.popups, &self.space, surface);
    }
}

impl BufferHandler for Compositor {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for Compositor {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

delegate_compositor!(Compositor);
delegate_shm!(Compositor);
