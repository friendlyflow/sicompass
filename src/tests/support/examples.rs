// Included by the tests that start the example programs.

/// The `target/<profile>` folder that holds `examples/<name>`.
///
/// It is normally the grandparent of the running test. With `build.build-dir` set in a
/// cargo config the test runs from there while cargo still puts finished programs in the
/// target folder, and the build folder only holds them under hashed names.
fn profile_dir() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile = exe.parent().unwrap().parent().unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("target")
        });
    if exe.starts_with(&target) {
        // Inside the target directory the profile is the folder above the
        // outermost `deps` or `build` on the way to the test: `debug/deps/<test>`
        // until Rust 1.99, `debug/build/<package>/<hash>/.../<test>` from 1.100.
        exe.ancestors()
            .take_while(|a| *a != target.as_path())
            .filter(|a| {
                matches!(
                    a.file_name().and_then(|n| n.to_str()),
                    Some("deps" | "build")
                )
            })
            .last()
            .and_then(|a| a.parent())
            .unwrap_or(profile)
            .to_path_buf()
    } else {
        // In a build folder elsewhere only the profile's name is of use. Its root is
        // unknown, and a folder above it may itself be called `build`, so this takes
        // the innermost `deps` or `build`: `<build-dir>/debug/deps/<test>` until Rust
        // 1.99, `<build-dir>/debug/build/<package>/<hash>/out/<test>` from 1.100.
        let profile = exe
            .ancestors()
            .skip(1)
            .find(|a| {
                matches!(
                    a.file_name().and_then(|n| n.to_str()),
                    Some("deps" | "build")
                )
            })
            .and_then(|a| a.parent())
            .unwrap_or(profile);
        target.join(profile.file_name().unwrap())
    }
}
