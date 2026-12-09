fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../proto/stardust/core/v1/core.proto");

    tonic_prost_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(&["../proto/stardust/core/v1/core.proto"], &["../proto"])?;

    Ok(())
}
