use std::error::Error;

use smithay::backend::{
    allocator::gbm::GbmDevice,
    drm::DrmDeviceFd,
    egl::{EGLContext, EGLDisplay},
    renderer::gles::GlesRenderer,
};

/// Cria um renderer GLES exclusivo para um dispositivo GBM já aberto pela sessão.
pub fn create_renderer(gbm: GbmDevice<DrmDeviceFd>) -> Result<GlesRenderer, Box<dyn Error>> {
    // SAFETY: o GBM permanece de propriedade do EGLDisplay e nenhum código externo
    // chama eglTerminate para este display; seu ciclo de vida fica restrito ao Smithay.
    let display = unsafe { EGLDisplay::new(gbm)? };
    let context = EGLContext::new(&display)?;
    // SAFETY: o contexto acabou de ser criado, não foi compartilhado e somente é
    // ativado nesta thread pelo renderer retornado.
    let renderer = unsafe { GlesRenderer::new(context)? };
    Ok(renderer)
}
