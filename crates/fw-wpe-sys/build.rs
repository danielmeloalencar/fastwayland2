// Compila o shim C do spike M0-10. Igual à referência, as bibliotecas são
// descobertas por pkg-config; os símbolos de link são emitidos DEPOIS do
// archive estático, senão o linker descarta as referências do shim.

fn main() {
    println!("cargo:rerun-if-changed=src/wpe_shim.c");
    let mut build = cc::Build::new();
    build.file("src/wpe_shim.c");
    build.flag_if_supported("-Wall");
    build.flag_if_supported("-Wextra");
    build.flag_if_supported("-Wno-unused-parameter");

    let mut libraries = Vec::new();
    for name in [
        "wpe-webkit-2.0",
        "wpebackend-fdo-1.0",
        "glib-2.0",
        "gobject-2.0",
    ] {
        let library = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(name)
            .unwrap_or_else(|error| panic!("{name} não encontrado: {error}"));
        for path in &library.include_paths {
            build.include(path);
        }
        libraries.push(library);
    }
    build.compile("fw-wpe-shim");

    for library in libraries {
        for path in &library.link_paths {
            println!("cargo:rustc-link-search=native={}", path.display());
        }
        for library_name in &library.libs {
            println!("cargo:rustc-link-lib=dylib={library_name}");
        }
    }
}
