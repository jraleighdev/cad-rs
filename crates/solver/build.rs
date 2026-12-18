//! Vendored libslvs — the SolveSpace geometric constraint solver (GPLv3).
//! Sources: solvespace/solvespace, see third_party/libslvs/README.md.

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let vendor = format!("{manifest}/../../third_party/libslvs");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .define("LIBRARY", None)
        .flag("-std=c++17")
        .flag("-w")
        .flag("-fno-strict-aliasing")
        .include(format!("{vendor}/src"))
        .include(format!("{vendor}/include"));

    // Eigen3 headers (header-only): probe linuxbrew then system paths.
    let eigen = ["/home/linuxbrew/.linuxbrew/include/eigen3", "/usr/include/eigen3"]
        .into_iter()
        .find(|p| std::path::Path::new(p).join("Eigen").is_dir())
        .expect(
            "Eigen3 headers not found — install with: brew install eigen (or apt install libeigen3-dev)",
        );
    build.include(eigen);

    for f in [
        "src/lib.cpp",
        "src/constrainteq.cpp",
        "src/entity.cpp",
        "src/expr.cpp",
        "src/system.cpp",
        "src/util.cpp",
        "shim/platform_shim.cpp",
    ] {
        build.file(format!("{vendor}/{f}"));
    }
    build.compile("slvs");
}
