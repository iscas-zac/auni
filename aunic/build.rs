fn main() {
    tonic_build::configure()
        .compile_protos(
            &["../proto/aunic.proto"],
            &["../proto"],
        )
        .unwrap();
}