fn main() {
    #[cfg(windows)]
    {
        // Integration tests instantiate Tao directly and need the v6 subclass APIs.
        println!(r#"cargo:rustc-link-arg-tests=/MANIFEST:EMBED"#);
        println!("cargo:rerun-if-changed=tests/gpu_probe.manifest");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}/tests/gpu_probe.manifest",
            env!("CARGO_MANIFEST_DIR")
        );
        use std::{env, path::PathBuf, process::Command};
        println!("cargo:rerun-if-changed=spectrum/IslandSpectrum.cs");
        let compiler = PathBuf::from(env::var_os("SystemRoot").expect("SystemRoot"))
            .join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
        std::fs::create_dir_all("binaries").expect("create binaries");
        let status = Command::new(compiler)
            .args([
                "/nologo",
                "/optimize+",
                "/platform:x64",
                r"/out:binaries\island-spectrum.exe",
                r"spectrum\IslandSpectrum.cs",
            ])
            .status()
            .expect("start .NET Framework C# compiler");
        assert!(status.success(), "audio spectrum helper build failed");
    }
    tauri_build::build()
}
