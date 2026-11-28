//! Canal e mensagens do IPC privilegiado do fast-wayland.

use std::io;

use calloop::generic::NoIoDrop;
use wayland_server::Display;

/// Despacha eventos de clientes mantendo o `Display` vivo no event loop.
///
/// Este é o único ponto de adaptação do wrapper `NoIoDrop` do wayland-server;
/// o compositor permanece livre de blocos `unsafe`.
pub fn dispatch_clients<D>(display: &mut NoIoDrop<Display<D>>, state: &mut D) -> io::Result<usize> {
    // SAFETY: o Display pertence ao Generic do calloop e sobrevive ao event loop;
    // a API NoIoDrop garante que este callback não o destrói durante o dispatch.
    unsafe { display.get_mut().dispatch_clients(state) }
}
