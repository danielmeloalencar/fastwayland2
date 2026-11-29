//! FFI do spike M0-10 (WPE WebKit 2.0 + WPEBackend-fdo).
//!
//! Este é um crate `*-sys`: todo `unsafe` fica aqui, com `// SAFETY:` em cada
//! chamada. O shim C em `src/wpe_shim.c` traduz a API GLib/WPE para uma única
//! função C, de modo que o binário do spike não precisa conhecer ponteiros.

use std::ffi::{c_char, c_int, CString};
use std::path::Path;

unsafe extern "C" {
    fn fw_wpe_run(
        html: *const c_char,
        width: u32,
        height: u32,
        duration_sec: c_int,
        frames_path: *const c_char,
    ) -> c_int;
}

/// Roda uma WebView WPE em processo por `duration_sec`, escrevendo o instante
/// (ms monotonic) de cada quadro SHM exportado em `frames_path`.
pub fn run(
    html: &str,
    width: u32,
    height: u32,
    duration_sec: u32,
    frames_path: &Path,
) -> Result<u32, String> {
    // SAFETY: `CString::new` garante NUL final e falha se o HTML contiver NUL
    // embutido; as strings vivem até o fim da chamada C, que não as retém.
    let html = CString::new(html).map_err(|error| format!("HTML com NUL: {error}"))?;
    // SAFETY: caminhos vindos de `Path` são convertidos com `into_vec` + NUL;
    // o shim abre o arquivo e o fecha antes de retornar.
    let path = CString::new(frames_path.as_os_str().as_encoded_bytes())
        .map_err(|error| format!("caminho com NUL: {error}"))?;
    // SAFETY: o shim C recebe ponteiros válidos e imutáveis, não mantém
    // referências a eles depois de `fw_wpe_run` retornar e não estoura o
    // tamanho dos inteiros (largura/altura/duração são conversion-safe aqui).
    let status = unsafe {
        fw_wpe_run(
            html.as_ptr(),
            width,
            height,
            duration_sec.min(i32::MAX as u32) as c_int,
            path.as_ptr(),
        )
    };
    match status {
        0 => Ok(duration_sec),
        1 => Err("não foi possível abrir o arquivo de quadros".into()),
        2 => Err("não foi possível criar o backend FDO".into()),
        other => Err(format!("shim WPE retornou {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_embedded_nul() {
        let result = run("a\0b", 100, 100, 1, Path::new("/tmp/opencode/nope"));
        assert!(result.is_err());
    }
}
