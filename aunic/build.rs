fn main() {
    tonic_build::configure()
        .out_dir("./src/pb")
        .compile_protos(
            &["../proto/aunic.proto"],
            &["../proto"],
        )
        .unwrap();
}